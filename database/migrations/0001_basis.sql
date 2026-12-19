-- Structuur van versie 0.2.0 t/m 0.7.1. IF NOT EXISTS: bestaande databases van die versies
-- hebben deze tabellen al en krijgen hiermee alleen een versienummer.
CREATE TABLE IF NOT EXISTS releases (
  id INTEGER PRIMARY KEY,
  discogs_id INTEGER UNIQUE,
  title TEXT NOT NULL,
  artist TEXT NOT NULL DEFAULT '',
  year INTEGER,
  label TEXT NOT NULL DEFAULT '',
  catno TEXT NOT NULL DEFAULT '',
  country TEXT NOT NULL DEFAULT '',
  genres TEXT NOT NULL DEFAULT '',
  styles TEXT NOT NULL DEFAULT '',
  formats TEXT NOT NULL DEFAULT '',
  medium TEXT NOT NULL DEFAULT 'CD',
  barcode TEXT NOT NULL DEFAULT '',
  cover TEXT,
  notes TEXT NOT NULL DEFAULT '',
  added_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS tracks (
  id INTEGER PRIMARY KEY,
  release_id INTEGER NOT NULL REFERENCES releases(id) ON DELETE CASCADE,
  position TEXT NOT NULL DEFAULT '',
  title TEXT NOT NULL,
  duration TEXT NOT NULL DEFAULT '',
  artist TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS tracks_release ON tracks(release_id);
