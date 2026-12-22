# Peron • Asisten terminal Rust

Peron memakai Rig (`rig-core`) dan Ratatui. Alur kerja mengacu pada commit
`86ede3ac7722d8edb173a0da457eb88198c43aaa`. Kalender dan bot Telegram tidak diperlukan.

## Mulai

Gunakan Rust stable dengan Cargo (edisi 2024). Siapkan CMake dan compiler C++ (Visual Studio Build Tools dengan Desktop development with C++ di Windows). Di Linux siapkan juga
pkg-config dan header OpenSSL. Pasang libclang atau gunakan binding bawaan whisper-rs dengan variabel lingkungan `WHISPER_DONT_GENERATE_BINDINGS=1` sebelum menjalankan Cargo. Jalankan dari direktori proyek.

```sh
cargo build --locked
cargo test --locked
cargo run --locked -- /help
```

Jalankan `cargo run --locked` untuk membuka wizard pertama kali. Pilih
Ollama, OpenAI atau API kompatibel OpenAI. Gunakan ↑↓ dan Enter, Ctrl+U
untuk mengosongkan isian, atau Esc untuk membatalkan. Buka `/model` untuk melihat daftar dari penyedia aktif.
Peron meminta `/api/tags` untuk Ollama atau `/models` relatif terhadap URL
dasar API dengan kunci yang dikonfigurasi. Daftar mengikuti akses akun
dan dapat mencakup model yang tidak mendukung chat.

Model saat ini ditandai **aktif**. Gunakan ↑↓ untuk memilih, PgUp/PgDn
untuk berpindah lima model, atau F5 untuk memuat ulang. Tekan Enter untuk
meninjau dan Enter lagi untuk menyimpan. Jika server tidak menyediakan
daftar, tekan Ctrl+U dan ketik nama model secara manual.

Untuk melihat daftar tanpa mengubah pengaturan, jalankan
`cargo run --locked -- /model`. Saat output dialihkan, hasilnya berupa
array JSON berisi nama model. Pilih model yang mendukung streaming dan pemanggilan alat.

### Pengaturan dari terminal

Buka `/settings`. Gunakan ↑↓ untuk memilih, Enter untuk membuka dan Esc
untuk kembali. Saat mengedit, gunakan Ctrl+U untuk mengosongkan teks
atau ←→ untuk mengganti pilihan. Tekan Enter untuk meninjau perubahan,
lalu Enter lagi untuk menyimpan.

| Menu | Yang bisa diubah |
|---|---|
| Model & API | Penyedia, alamat server, kunci API, dan model |
| API kustom | Masukkan URL, kunci API, dan model untuk server kompatibel OpenAI |
| Chat & tampilan | Streaming, jumlah pesan dalam konteks, alat AI, dan statistik jawaban |
| Audio rapat | Pilih sumber suara peserta dan mikrofon opsional dari daftar perangkat Windows |
| Transkripsi | Lokasi model Whisper, kode bahasa atau `auto`, dan transkripsi langsung |
| Overlay | Tampilan jendela rekaman Windows |
| Pengingat latar | Status, pemasangan, mulai, berhenti, atau hapus layanan Windows |
| Variabel .env | Pengaturan proyek yang didukung Peron, termasuk penyedia, URL, dan model AI |

Pengaturan audio, transkripsi, dan overlay ditulis ke `.env` di direktori
proyek. Peron membuat berkas jika belum ada. Perubahan berlaku pada
rekaman atau transkripsi berikutnya. Rekaman yang berjalan tetap memakai
pilihan sebelumnya.

`/setup` mengulang wizard. `/provider` dan `/model` membuka pilihan AI.
Menu **Model & API** menyimpan preferensi AI di SQLite. Untuk memperbarui
`PERON_PROVIDER`, `PERON_BASE_URL`, dan `PERON_MODEL` di `.env` sekaligus,
pilih **Variabel .env → Penyedia, URL, dan model AI**. Mengubah penyedia
atau URL menghapus konteks AI. Saat mulai ulang, Peron mengutamakan
variabel terminal, lalu `.env`, SQLite, dan nilai bawaan. Hapus variabel
yang diatur langsung di terminal sebelum mengeditnya lewat Peron.

Editor tidak menulis kunci API ke `.env`. Jika sudah ada `PERON_API_KEY`,
Peron mencegah perubahan URL di berkas agar kunci lama tidak terkirim
ke server lain.

Isian kunci disamarkan. Windows menyimpan kunci yang diketik di Credential
Manager per URL. Di sistem lain kunci dari wizard berlaku selama sesi.
`PERON_API_KEY` digunakan untuk `PERON_BASE_URL` yang ditentukan lewat
lingkungan atau `.env`, dengan URL bawaan OpenAI jika kosong. Untuk API
lain, atur keduanya bersama. Gunakan HTTPS untuk server eksternal.

Perubahan model langsung berlaku setelah disimpan. Jalankan `/doctor` jika
ingin memeriksa
daftar model, akses API, SQLite, FFmpeg, keberadaan berkas Whisper serta
perangkat DirectShow dan status pengingat latar di Windows. Pemeriksaan
tidak merekam atau mengirim prompt. Server API yang tidak menyediakan
`/models` bisa gagal diperiksa meski chat berfungsi. Untuk cek sekali jalan
gunakan `cargo run --locked -- /doctor`.

### Ollama

Jalankan `ollama serve` jika layanan belum aktif, lalu di terminal lain jalankan

```sh
ollama pull llama3.1:latest
cargo run --locked
```

Default Ollama memakai `http://localhost:11434`. Untuk model lain gunakan
`PERON_MODEL=qwen3:8b cargo run --locked -- "Halo"` setelah mengunduh modelnya.

### API kompatibel OpenAI Chat Completions

Buka **/settings → API kustom** untuk menghubungkan server yang mendukung
OpenAI Chat Completions dengan autentikasi Bearer. Masukkan URL dasar
seperti `https://api.example.com/v1`. Jika kamu menempelkan alamat lengkap
yang diakhiri `/chat/completions`, Peron mengambil URL dasarnya. Setelah
kunci API diisi, pilih model dari daftar atau ketik ID model secara manual.
Konfirmasi untuk mengganti penyedia aktif. Kunci dari server sebelumnya
tidak ikut dikirim ke URL baru.

Untuk konfigurasi lewat lingkungan, isi pengaturan berikut di `.env` dan tambahkan kunci pribadi lewat
`PERON_API_KEY` di pengelola rahasia atau di `.env` lokal.

```dotenv
PERON_PROVIDER=api
PERON_MODEL=gpt-4o-mini
PERON_BASE_URL=https://api.openai.com/v1
```

Jalankan `cargo run --locked -- "Halo"` untuk satu pertanyaan atau
`cargo run --locked` untuk percakapan. Untuk server lain, ganti URL dasar
dan model. Rig menambahkan `/chat/completions` ke URL API.
Gunakan endpoint tepercaya karena kunci, profil, percakapan dan hasil alat
dapat dikirim ke sana. Jangan menyimpan rahasia di profil.

## Dashboard

Chat tetap di layar utama. Bilah atas menampilkan penyedia, model, dan status proses atau rekaman. Tekan tombol berikut untuk membuka panel tanpa menghapus draf. Esc kembali satu langkah.

| Tombol | Perintah | Panel |
| --- | --- | --- |
| F1 | `/help` | Pintasan dan daftar perintah |
| F2 | `/settings` | Pengaturan, termasuk API kustom |
| F3 | `/model` | Model dari penyedia aktif |
| F4 | `/session` | Konteks chat, token, pengingat, dan rekaman |

Dashboard dan perintah sekali jalan menandai pesan sistem dengan label
`ERROR` (merah), `WARNING` (kuning), `INFO` (sian), atau `SUCCESS` (hijau).
Jawaban AI dan teks rapat ditampilkan terpisah dari status sistem.
Gunakan `$env:NO_COLOR = "1"` di PowerShell untuk menonaktifkan warna.
Jika stdout dialihkan, `/list`, `/remind`, dan `/delete` tetap menghasilkan
JSON tanpa dekorasi. Kesalahan perintah sekali jalan dikirim ke stderr.

- Enter mengirim. Ctrl+J menambah baris. Shift+Enter juga bisa jika terminal membedakannya. Gunakan ← →, Home, End, Backspace, Delete atau tempel teks beberapa baris.
- Ketik `/` untuk membuka menu mengambang dan pilih dengan ↑↓. Kolom chat menampilkan pratinjau. Enter, Tab, atau → melengkapi perintah yang masih sebagian. Tambahkan argumen jika perlu, lalu tekan Enter untuk menjalankan. Jika sudah diketik lengkap, Enter langsung menjalankan perintah. Esc menutup menu. `/help` menampilkan daftar perintah. Salah ketik perintah tidak dikirim ke AI.
- ↑↓ menelusuri 100 input terakhir di memori sesi. `/history` dan `/list` membuka panel sementara. Esc kembali, PgUp/PgDn menggulir.
- Jawaban chat mengalir sebagai teks dan ditata sebagai Markdown setelah selesai. Esc membatalkan permintaan. Tindakan alat yang sudah dijalankan bisa tetap berlaku. Periksa `/list` jika perlu.
- Ctrl+L, `/clear`, atau `/new` membuka beranda dan mengosongkan konteks AI saat idle. Sesi yang telah disimpan tetap tersedia. Riwayat input tetap tersedia hingga keluar dengan Ctrl+Q atau Ctrl+C.
- Gulir dengan roda mouse atau klik `[▲]` dan `[▼]`. Di chat, tombol muncul di kanan atas saat pesan melebihi tinggi layar. Klik `[End]` untuk kembali ke pesan terbaru. PgUp/PgDn dan End juga bisa dipakai.
- Saat panel atau menu `/` terbuka, roda mouse dan tombol di tepi bawah menggerakkan pilihan atau menggulir isi panel. Enter mengonfirmasi pilihan. Di Windows Terminal, tahan Shift saat menyeleksi teks dengan mouse.
- Secara bawaan konteks AI menyimpan dua pasang pesan terakhir. Perintah sekali jalan melewati wizard dan mengembalikan hasil lengkap.
- `/remind 14:30 Minum air`, `/list`, dan `/delete 14:30` berjalan tanpa model. Penghapusan mencakup semua pesan pada jam itu.
- Pengingat sekali pakai disimpan di SQLite. Aktifkan proses latar Windows di bawah untuk menerima notifikasi setelah dashboard ditutup.
- `/profile` membaca profil. `/profile Saya suka jawaban pendek` mengganti seluruh isi. Untuk menyunting dengan model, awali pesan dengan “ubah profil” atau “update my profile”. Salinan sebelumnya disimpan di `profile.md.bak`.

Di **/settings → Chat & tampilan**, ubah perilaku pesan berikutnya.

- `PERON_CHAT_STREAM` mengatur streaming di dashboard. Matikan jika server hanya mengirim jawaban lengkap.
- `PERON_CHAT_CONTEXT` mengatur jumlah pasangan pesan yang disertakan, dari 0 sampai 20. Mengurangi jumlah ini membuang konteks lama dari memori AI.
- `PERON_CHAT_TOOLS` mengatur penggunaan alat AI. Saat nonaktif, perintah lokal seperti `/remind` tetap tersedia.
- `PERON_CHAT_DETAILS` mengatur statistik per jawaban. Waktu dihitung dari pengiriman sampai teks pertama terlihat dan sampai jawaban lengkap. Token ditampilkan jika penyedia melaporkannya.

### Melanjutkan percakapan

Setelah jawaban berhasil, buka `/new` atau jalankan ulang Peron dari folder yang sama. Klik kartu di beranda atau tekan F6, F7, atau F8 untuk membuka sesi terbaru hingga terlama. Ketik langsung di beranda untuk mulai chat baru. F4 tetap menampilkan statistik sesi aktif.

Secara bawaan Peron menyimpan **tiga sesi terakhir** di SQLite lokal tanpa enkripsi. Sesi keempat menggantikan yang paling lama tidak digunakan. Isi kartu berasal dari pertanyaan pertama. Hanya pasangan pertanyaan dan jawaban chat yang selesai, nama model, dan waktu yang disimpan. Hindari mengetik rahasia di chat. Saat melanjutkan, konteks mengikuti batas `PERON_CHAT_CONTEXT` dan dikirim ke penyedia aktif saat kamu bertanya lagi.

- `/forget` menghapus sesi yang sedang dibuka dari SQLite. Riwayat input di memori tetap ada sampai keluar.
- Untuk menyembunyikan kartu dan menghentikan penyimpanan, nonaktifkan **F2 → Chat & tampilan → Simpan sesi lokal** atau atur `PERON_CHAT_SAVE=false`. Sesi lama tetap di database.

### Tujuh alat yang bisa dipakai tanpa AI

Ketik perintah di dashboard atau jalankan dari terminal. Perintah eksplisit tetap tersedia saat `PERON_CHAT_TOOLS=false`. Jika belum menyiapkan AI, tekan Esc di layar setup atau gunakan mode sekali jalan. Empat alat jaringan memerlukan internet dan tidak memerlukan kunci API.

| Perintah | Hasil |
| --- | --- |
| `/search B.J. Habibie` | Maksimal lima judul, cuplikan, dan tautan dari Bing atau DuckDuckGo |
| `/news teknologi Indonesia` | Maksimal lima berita dari Google News atau Bing News dengan penerbit dan waktu jika tersedia |
| `/finance BBCA.JK` | Harga terakhir, mata uang, perubahan, persentase, dan waktu dari Yahoo Finance |
| `/browse https://www.rust-lang.org/` | Judul, domain, alamat tujuan, dan teks utama artikel |
| `/remind 14:30 Rapat tim` | Simpan pengingat sekali pakai ke SQLite |
| `/list` | Tampilkan pengingat yang belum dikirim |
| `/delete 14:30` | Hapus semua pengingat aktif pada jam itu dan tampilkan jumlahnya |

```powershell
peron /search "sejarah B.J. Habibie"
peron /news "teknologi Indonesia"
peron /finance IHSG
peron /browse "https://www.rust-lang.org/"
peron /finance BTC-USD | ConvertFrom-Json
```

Di panel pencarian, gunakan ↑↓ atau roda mouse untuk memilih hasil. Enter membaca artikel di Peron. PgUp/PgDn menggulir teks. Esc membatalkan permintaan, kembali ke hasil sebelumnya, atau menutup panel. Hasil perintah langsung tidak menjadi konteks model.

Ketika stdout dialihkan, ketujuh perintah menghasilkan JSON. Pencarian dan pengingat menghasilkan array, harga dan artikel menghasilkan objek. Jika terjadi kesalahan, Peron menulis pesan ke stderr dan mengembalikan kode keluar gagal. Hasil pencarian kosong menghasilkan `[]`.

- Kueri web dikirim ke Bing dan jika perlu DuckDuckGo. Berita memakai RSS dengan wilayah Indonesia. Peron menyaring duplikat dan mengurutkan berita berdasarkan kecocokan dan tanggal. Model menggunakan kembali hasil kueri web yang sama selama satu jawaban. Periksa tautan sumber sebelum mengandalkan jawaban.
- Harga dapat tertunda. Gunakan simbol Yahoo seperti `AAPL`, `BBCA.JK`, `BTC-USD`, dan `USDIDR=X`, atau alias `IHSG`, `NASDAQ`, `DOW`, `DJI`, dan `S&P 500`. Peron mencoba endpoint Yahoo kedua saat yang pertama gagal. Data yang hilang ditampilkan sebagai `n/a` atau `null` di JSON.
- Batas waktu setiap sumber pencarian dan harga lima detik, keseluruhan operasi jaringan maksimal 15 detik. Koneksi sementara yang gagal dapat dicoba sekali lagi. Peron tidak mencoba ulang sumber yang mengembalikan HTTP 403 atau 429.
- Pembaca artikel menerima HTTPS port 443 dengan nama domain dan IPv4 publik. Peron memeriksa ulang tujuan pada setiap pengalihan, maksimal tiga kali. Batas unduhan 2 MB dan teks 6.000 karakter. PDF, halaman login, CAPTCHA, dan konten yang memerlukan JavaScript tidak didukung.
- Perintah jaringan mengirim topik, simbol, atau URL ke layanan terkait. Hindari memasukkan rahasia. Ketersediaan sumber gratis bergantung pada jaringan dan format situs. Periksa tindakan model dengan `/list` setelah membaca konten eksternal.

Tes integrasi menjalankan kedua protokol dengan server simulasi lokal,
termasuk pemanggilan alat dan penyimpanan SQLite. Tes tidak memakai kunci
asli, model lokal, atau layanan web eksternal.

## SQLite dan layanan pengingat Windows

Jalankan Peron dari folder proyek. Database lokal `reminder/peron.sqlite3`
menyimpan pengingat, preferensi, dan sesi chat lokal. SQLite sudah disertakan lewat
`rusqlite`. Saat database pertama kali dibuat, Peron mengimpor
`reminder/reminders.json` satu kali dan mempertahankan berkas aslinya.
Jika ada data tidak valid, perbaiki JSON lalu coba lagi. Seluruh impor
dibatalkan jika salah satu entri tidak valid.

Peron mengaktifkan WAL secara otomatis saat membuka penyimpanan untuk
menulis, termasuk pada database lama. Koneksi penulis memakai
`synchronous=FULL`. Simpan database di disk lokal. Saat Peron berjalan,
berkas `-wal` dan `-shm` bisa muncul di samping database. Untuk membuat
cadangan gunakan fitur backup SQLite atau tutup dashboard dan hentikan
worker sebelum menyalin database beserta berkas pendampingnya.

Jika proses lain sedang menulis, SQLite menunggu dengan jeda 1–10 ms
hingga lima detik per perebutan kunci. Bila muncul pesan database masih
dipakai, pastikan aplikasi lain tidak menahan transaksi. Perintah lokal
seperti `/list`, `/remind`, dan `/delete` tidak perlu memuat pengaturan AI.

`/remind 14:30 Rapat tim` memilih pukul 14.30 waktu lokal hari ini atau
besok jika jamnya sudah lewat. Pengingat untuk menit sekarang langsung
jatuh tempo. Setelah komputer tertidur atau mati, pengingat yang terlewat
dikirim saat proses latar atau dashboard kembali berjalan.

### Setup pertama di terminal Windows

Wizard `/setup` menawarkan pengingat latar saat pertama kali dibuka di Windows.
Pilih `y` lalu Enter untuk memasang atau biarkan pilihan awal Tidak.
Konfirmasi di layar terakhir untuk menyimpan dan menjalankan pilihan.

Peron menyimpan pilihan per akun Windows di
`%LOCALAPPDATA%\Peron\background-setup.done`. Pengguna yang sudah memiliki
worker tidak ditanya lagi. Perintah sekali jalan seperti `peron /list`
melewati setup. Jika pemasangan gagal, dashboard tetap bisa dipakai.

### Kelola dari Peron

| Perintah | Fungsi |
|---|---|
| `/background` | Tampilkan status dan daftar perintah |
| `/background status` | Periksa status layanan |
| `/background install` | Pasang atau perbarui dan langsung jalankan |
| `/background start` | Jalankan kembali layanan |
| `/background stop` | Hentikan sampai login berikutnya atau sampai dijalankan lagi |
| `/background uninstall` | Hapus layanan dan executable tanpa menghapus pengingat |

Perintah ini juga bisa dipanggil dari shell, misalnya
`cargo run --locked -- /background status`. Peron menjalankan
`scripts/peron-service.ps1` melalui Windows PowerShell, jadi gunakan
folder proyek tepercaya dan pastikan kebijakan PowerShell mengizinkan skrip.
Tidak diperlukan koneksi ke model AI.

Installer membangun `peron-worker.exe` versi release, memeriksa database,
menyalin executable ke `%LOCALAPPDATA%\Peron`, dan mendaftarkan tugas
`Peron-Reminders-<SID>` di Windows Task Scheduler. Tugas langsung berjalan
dan otomatis dimulai lagi saat pengguna login. Status yang diharapkan
adalah `Running`. Ulangi instalasi setelah memperbarui aplikasi atau
memindahkan folder proyek. Setiap akun memiliki satu tugas Peron.

Proses berjalan di sesi pengguna dengan hak biasa selama login agar bisa
menampilkan kotak pengingat Windows selama 60 detik. Saat logout, pengingat
menunggu login berikutnya. Hanya pengingat yang berjalan di latar.
Mikrofon, rekaman rapat, Whisper, dan model AI tetap nonaktif di proses ini.

Untuk menguji, buat pengingat satu menit ke depan, tutup dashboard dengan
Ctrl-Q, lalu tunggu notifikasi. Selama proses latar aktif, dashboard tidak
mengirim ulang notifikasi yang sama. Jika proses berhenti, dashboard aktif
mengambil alih setelah sekitar 15 detik.

Di Linux, gunakan `cargo run --locked --bin peron-worker` untuk
menguji proses latar dengan keluaran terminal.

## Rekam audio Zoom di Windows

Jalankan Peron di PC Windows yang menjalankan Zoom. Fitur ini bekerja lokal,
tanpa model AI atau akses akun Zoom. Beri tahu peserta dan dapatkan izin
sebelum merekam. Zoom tidak menampilkan pemberitahuan rekaman Peron.

1. Pasang FFmpeg untuk Windows dengan dukungan DirectShow, misalnya lewat
   `winget install Gyan.FFmpeg`. Buka PowerShell baru, jalankan Peron,
   lalu pilih **F2 → Audio rapat → Suara peserta**. Peron mencari input
   audio Windows lewat FFmpeg. Tekan F5 untuk mencari lagi setelah
   menghubungkan perangkat. Jika daftar kosong, periksa instalasi FFmpeg
   dan aktifkan perangkat di Windows. Nama perangkat juga bisa diisi manual.
2. Pilih sumber suara peserta.
   - **Stereo Mix** dapat diaktifkan di pengaturan suara Windows jika driver
     mendukungnya. Pilih speaker yang sesuai di Zoom. Semua suara pada
     keluaran tersebut bisa ikut terekam, termasuk notifikasi aplikasi lain.
   - **VB-CABLE** memungkinkan pemisahan suara Zoom. Atur Speaker Zoom ke
     CABLE Input. Buka `mmsys.cpl`, pilih tab Recording, lalu CABLE Output →
     Properties → Listen. Aktifkan “Listen to this device” dan arahkan ke
     headphone fisik agar suara rapat tetap terdengar. Pilih mikrofon fisik
     di Zoom untuk menghindari umpan balik.
3. Gunakan ↑↓ untuk memilih, Enter untuk meninjau, lalu Enter untuk
   menyimpan. Di **Suara saya**, pilih **Jangan rekam suara saya** atau
   pilih mikrofon fisik. Perubahan berlaku pada rekaman berikutnya.
   Peron menyimpan pilihan di `.env`. Contoh untuk VB-CABLE tanpa mikrofon

   ```dotenv
   PERON_MEETING_AUDIO="CABLE Output (VB-Audio Virtual Cable)"
   PERON_MEETING_MIC=
   ```

   Biarkan mikrofon kosong untuk merekam suara peserta saja. Isi dengan
   nama mikrofon fisik jika ingin menyertakan suaramu. **Mute di Zoom
   tidak mematikan mikrofon yang direkam langsung oleh Peron.**
4. Jalankan `cargo run --locked`. Saat mencoba speaker Zoom, ketik
   `/record`, tunggu beberapa detik, lalu `/stop`. Dengarkan hasil tes
   sebelum rapat. Periksa meter audio saat speaker berbunyi. Ctrl-Q juga
   menghentikan rekaman saat keluar.

Hasil audio mono 24 kHz disimpan di `recordings/meeting-*.flac` dan
diabaikan Git. Peron tidak mengunggah rekaman. Untuk menguji pencampuran
audio sintetis tanpa perangkat fisik, gunakan
`cargo test --locked mix_and_decode -- --ignored` dengan FFmpeg di PATH.

## Whisper lokal

Nama paket dan executable sekarang `peron`. Jika memakai konfigurasi lama,
ubah awalan variabel `EV_` menjadi `PERON_` di `.env`. Pengaturan Whisper
terpisah dari model percakapan Rig. Transkrip tidak dikirim ke LLM.

1. Unduh [Whisper Small multibahasa](https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-small.bin)
   dari distribusi whisper.cpp. Cocokkan SHA-256 dengan metadata berkas
   di halaman tersebut. Simpan di `models/ggml-small.bin`. Hindari varian
   `.en` untuk rapat bahasa Indonesia.
2. Atur `PERON_WHISPER_LANGUAGE=id` atau gunakan `auto` untuk deteksi bahasa.
   Untuk model GGML lain, ubah `PERON_WHISPER_MODEL`.
3. Jalankan `cargo run --locked`, lalu gunakan `/record` dan `/stop` di
   dashboard Windows. Peron memproses audio mono 16 kHz dengan whisper-rs
   di CPU setiap lima detik. Waktu inferensi menambah jeda. Teks muncul di
   terminal dan disimpan di samping FLAC sebagai berkas TXT bertanda waktu.
   Saat berhenti, tunggu hingga potongan terakhir selesai diproses.
4. Jika CPU tertinggal, potongan yang dilewati ditandai di dashboard.
   FLAC tetap direkam walaupun model gagal dimuat. Gunakan
   `PERON_LIVE_TRANSCRIPT=false` jika hanya ingin merekam audio.

Untuk transkripsi ulang di Windows atau Linux, gunakan FFmpeg dan jalankan
`cargo run --locked -- /transcribe "rekaman rapat.flac"`. Perintah ini juga
tersedia di dashboard. Pemrosesan menggunakan potongan 25 detik, sehingga
kata di batas potongan bisa terputus. Teks disimpan di folder sumber dengan
ekstensi `.txt`. Pindahkan transkrip lama dahulu karena Peron tidak akan
menimpanya. Berkas di luar `recordings/` tidak otomatis diabaikan Git.

### Overlay perekaman Windows

Ketik `/record` di dashboard. Panel kecil di kanan atas tetap terlihat di atas
jendela biasa. Seret bagian judul untuk memindahkannya. Panel menampilkan
potongan transkrip terbaru jika Whisper aktif. Teks panjang bisa terpotong
di panel. Teks lengkap tetap tersedia di terminal dan berkas TXT.

| Terminal | Tombol overlay | Hasil |
|---|---|---|
| `/pause` | Jeda | Hentikan sementara aliran audio ke FLAC dan Whisper |
| `/resume` | Lanjutkan | Lanjutkan sesi yang sama |
| `/stop` | Stop | Selesaikan berkas dan tutup panel |

Durasi dihitung dari sampel audio yang diteruskan. Saat jeda, perangkat
tetap terbuka dan Peron membuang sampel baru. Whisper bisa menyelesaikan
teks dari audio sebelum jeda. Waktu dalam transkrip mengikuti audio yang
disimpan. Rekaman hanya berisi audio, tanpa video atau tangkapan layar.

Meter menunjukkan tingkat rata-rata kuadrat (RMS) dan puncak sinyal campuran
dalam dBFS. Jika meter tetap menunjukkan Hening ketika peserta berbicara,
periksa sumber audio di Windows. Meter tetap berfungsi saat Whisper dimatikan.

Jika panel gagal dibuka, gunakan perintah terminal. Panel bisa terlihat
saat berbagi layar. Atur `PERON_OVERLAY=false` sebelum membuka Peron untuk
menonaktifkannya.

Implementasi Rust ini mengadaptasi pola [kontrol rekaman](https://github.com/obs-rust/obs-studio/blob/44280162addc277bb01f02b03b3135dab5416fda/frontend/widgets/OBSBasic_Recording.cpp.hpp),
[durasi aktif](https://github.com/obs-rust/obs-studio/blob/44280162addc277bb01f02b03b3135dab5416fda/frontend/widgets/OBSBasicStatusBar.cpp.hpp),
dan [meter audio](https://github.com/obs-rust/obs-studio/blob/44280162addc277bb01f02b03b3135dab5416fda/rust/obs-audio-controls/src/volmeter.rs)
dari obs-rust/obs-studio. Peron memakai panel Win32 dan dua proses FFmpeg
untuk pengambilan audio DirectShow dan pengodean. OBS tidak perlu dipasang.

## Benchmark pengingat

Jalankan dari direktori proyek dengan Python 3 dan SQLite lokal.

```sh
cargo build --locked --bin peron
python3 scripts/bench-reminders.py --csv hasil.csv
```

Gunakan nama berkas CSV baru. Skrip juga menerima `--binary`, `--rounds`
dan `--seconds`. Tiap putaran memakai direktori sementara berisi 100
pengingat. Delapan proses CLI paralel menjalankan siklus `/remind`,
`/list`, dan `/delete`. Waktu mencakup peluncuran proses hingga hasilnya
diterima. Skrip memeriksa respons JSON, data awal, dan integritas SQLite.
P95 dan P99 memakai peringkat terdekat ke atas dari seluruh sampel.

Hasil build debug pada Linux cloud dengan kuota empat CPU. Setiap putaran
berlangsung 60 detik. Baris gabungan memakai semua sampel dari tiga putaran P0.

| Versi | Perintah | P50 (ms) | P95 (ms) | P99 (ms) | Perintah/detik |
|---|---:|---:|---:|---:|---:|
| Awal 029214f, sesi terdahulu | 6.864 | 37,57 | 212,78 | 653,86 | 114,02 |
| Awal 029214f, diuji ulang di sesi P0 | 12.588 | 17,77 | 122,24 | 366,34 | 209,54 |
| P0 putaran 1 | 22.497 | 13,17 | 56,11 | 68,28 | 374,78 |
| P0 putaran 2 | 19.605 | 16,42 | 62,49 | 82,91 | 326,31 |
| P0 putaran 3 | 20.163 | 15,74 | 61,78 | 84,51 | 335,76 |
| P0 gabungan | 62.265 | 15,01 | 60,05 | 78,77 | 345,61 |

Ketiga putaran P0 selesai tanpa kegagalan. P99 gabungan per perintah
mencapai 84,79 ms untuk `/remind`, 29,55 ms untuk `/list`, dan 85,37 ms
untuk `/delete`. P95 gabungan melampaui target 60 ms sebesar 0,05 ms.
Hasil dipengaruhi beban mesin dan latensi disk. Pengukuran ini tidak
mencakup inferensi AI, audio, atau pengiriman notifikasi Windows.
