//! Local dashboard conversations, separate from model context and command history.
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};

pub struct Card {
    id: String,
    pub title: String,
    pub updated: String,
    pub count: usize,
}
pub struct Turn {
    pub question: String,
    pub answer: String,
    pub model: String,
}
pub struct Sessions {
    db: Connection,
    pub cards: Vec<Card>,
    pub active: Option<String>,
}
impl Sessions {
    pub fn open(db: Connection) -> Result<Self> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS chat_turns(
            id INTEGER PRIMARY KEY, session TEXT NOT NULL, question TEXT NOT NULL,
            answer TEXT NOT NULL, model TEXT NOT NULL, updated TEXT NOT NULL);
            CREATE INDEX IF NOT EXISTS chat_by_session ON chat_turns(session,id);",
        )?;
        let mut store = Self {
            db,
            cards: vec![],
            active: None,
        };
        store.refresh()?;
        Ok(store)
    }
    fn refresh(&mut self) -> Result<()> {
        let mut stmt=self.db.prepare("SELECT session,
            (SELECT substr(question,1,100) FROM chat_turns WHERE session=t.session ORDER BY id LIMIT 1),
            updated,count(*),max(id) FROM chat_turns t GROUP BY session ORDER BY max(id) DESC LIMIT 3")?;
        self.cards = stmt
            .query_map([], |row| {
                Ok(Card {
                    id: row.get(0)?,
                    title: row
                        .get::<_, String>(1)?
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                    updated: row.get(2)?,
                    count: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(())
    }
    pub fn append(&mut self, question: &str, answer: &str, model: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        let id:String=tx.query_row("INSERT INTO chat_turns(session,question,answer,model,updated)
          VALUES(coalesce(?1,hex(randomblob(16))),?2,?3,?4,strftime('%d/%m %H:%M','now','localtime')) RETURNING session",
          params![self.active,question,answer,model],|r|r.get(0))?;
        tx.execute(
            "DELETE FROM chat_turns WHERE session NOT IN
            (SELECT session FROM chat_turns GROUP BY session ORDER BY max(id) DESC LIMIT 3)",
            [],
        )?;
        tx.commit()?;
        self.active = Some(id);
        self.refresh()
    }
    pub fn resume(&mut self, index: usize) -> Result<Vec<Turn>> {
        let card = &self.cards[index];
        let mut stmt = self
            .db
            .prepare("SELECT question,answer,model FROM chat_turns WHERE session=?1 ORDER BY id")?;
        let turns = stmt
            .query_map([&card.id], |r| {
                Ok(Turn {
                    question: r.get(0)?,
                    answer: r.get(1)?,
                    model: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(!turns.is_empty(), "Sesi tidak lagi tersedia.");
        self.active = Some(card.id.clone());
        Ok(turns)
    }
    pub fn forget(&mut self) -> Result<()> {
        self.db
            .execute("DELETE FROM chat_turns WHERE session=?1", [&self.active])?;
        self.active = None;
        self.refresh()
    }
}

#[test]
fn reopen_continue_and_forget() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("test.db");
    let open = || Sessions::open(Connection::open(&file)?);
    let mut s = open()?;
    for i in 0..4 {
        s.active = None;
        s.append(&format!("chat {i}"), "answer", "demo")?;
    }
    drop(s);
    let mut s = open()?;
    assert_eq!(s.cards.len(), 3);
    assert_eq!(s.resume(2)?[0].question, "chat 1");
    s.append("lanjut", "ok", "other")?;
    assert_eq!(s.cards[0].count, 2);
    assert_eq!(s.resume(0)?[1].answer, "ok");
    s.forget()?;
    assert_eq!(open()?.cards.len(), 2);
    Ok(())
}
