"""Stress the installed CLI in temporary projects using only the Python stdlib."""
import argparse
import csv
import itertools
import json
import math
import os
import sqlite3
import statistics
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path

COMMANDS = ("/remind", "/list", "/delete")


def report(samples, seconds):
    print(f"{len(samples)} successes in {seconds:.2f}s ({len(samples)/seconds:.2f}/s)")
    for command in ("all", *COMMANDS):
        ms = sorted(t for t, op, *_ in samples if command == "all" or op == command)
        if ms:
            p95, p99 = (ms[math.ceil(len(ms) * q) - 1] for q in (.95, .99))
            print(f"{command:8} n={len(ms)} p50={statistics.median(ms):.2f} "
                  f"p95={p95:.2f} p99={p99:.2f} max={ms[-1]:.2f} ms", flush=True)


def benchmark(binary, directory, db, seconds):
    def run(*args):
        start = time.perf_counter()
        proc = subprocess.run([binary, *args], cwd=directory, timeout=10,
                              capture_output=True, check=True)
        elapsed = (time.perf_counter() - start) * 1000
        return elapsed, json.loads(proc.stdout)

    seed = [("2099-10-10 10:10", str(i)) for i in range(100)]
    db.executemany("INSERT INTO reminders(due,message) VALUES(?,?)", seed)
    db.commit()
    # Match the original workload and keep the seed connection open.
    for _ in range(100):
        run("/list")
        run("/remind", "11:11", "single")
        run("/delete", "11:11")

    def worker(i):
        key = f"09:{i:02d}"
        samples, errors = [], []
        for cycle in itertools.count():
            if time.perf_counter() - start >= seconds:
                break
            msg = f"load-{i}-{cycle}"
            for args in [("/remind", key, msg), ("/list",), ("/delete", key)]:
                try:
                    elapsed, rows = run(*args)
                    if [r["message"] for r in rows if r["time"] == key] != [msg]:
                        raise ValueError("unexpected reminder data")
                    samples.append((elapsed, args[0], i, cycle))
                except (subprocess.SubprocessError, ValueError, KeyError) as error:
                    errors.append(str(error))
        return samples, errors

    start = time.perf_counter()
    with ThreadPoolExecutor(8) as executor:
        results = list(executor.map(worker, range(8)))
    elapsed = time.perf_counter() - start
    samples = [row for batch, _ in results for row in batch]
    errors = [error for _, batch in results for error in batch]
    report(samples, elapsed)
    if db.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
        raise RuntimeError("SQLite integrity check failed")
    if db.execute("SELECT due,message FROM reminders WHERE delivered IS NULL ORDER BY id").fetchall() != seed:
        raise RuntimeError("Unexpected final rows")
    if errors or not samples:
        raise RuntimeError(f"{len(errors)} failures, first errors: {errors[:3]}")
    print("0 failures, integrity OK, seed intact", flush=True)
    return samples, elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/peron" + (".exe" if os.name == "nt" else "")))
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    if min(args.rounds, args.seconds) < 1:
        parser.error("rounds and seconds must be positive")
    binary = args.binary.resolve(strict=True)
    combined, duration = [], 0
    for index in range(1, args.rounds + 1):
        print(f"Round {index}", flush=True)
        with tempfile.TemporaryDirectory() as tmp:
            subprocess.run([binary, "/list"], cwd=tmp, check=True, stdout=subprocess.DEVNULL)
            with closing(sqlite3.connect(Path(tmp) / "reminder/peron.sqlite3")) as db:
                samples, elapsed = benchmark(binary, tmp, db, args.seconds)
                combined.extend((*row, index) for row in samples)
                duration += elapsed
    print("Combined")
    report(combined, duration)
    if args.csv:
        with args.csv.open("x", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(["ms", "command", "worker", "cycle", "round"])
            writer.writerows(combined)


if __name__ == "__main__":
    main()
