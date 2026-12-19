-- Login (0.9.0): hooguit één wachtwoord, alleen als hash. Van een sessie staat alleen de hash van het token hier.
CREATE TABLE login (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  hash TEXT NOT NULL
);
CREATE TABLE sessies (
  token TEXT PRIMARY KEY,
  gebruikt INTEGER NOT NULL
) WITHOUT ROWID;
