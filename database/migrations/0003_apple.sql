-- Koppeling met Apple Music (0.12.0). Een album zonder rij in apple_albums is nog niet opgezocht.
-- Links staan hier niet: die volgen uit land, album_id en apple_id.
CREATE TABLE apple_albums (
  release_id INTEGER PRIMARY KEY REFERENCES releases(id) ON DELETE CASCADE,
  stand TEXT NOT NULL CHECK (stand IN ('gevonden', 'controleren', 'niets')),
  album_id INTEGER,
  titel TEXT NOT NULL DEFAULT '',
  artiest TEXT NOT NULL DEFAULT '',
  land TEXT NOT NULL,
  handmatig INTEGER NOT NULL DEFAULT 0,
  -- 1: de nummers die op het album ontbraken zijn ook los gezocht.
  los_gezocht INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE apple_tracks (
  track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
  apple_id INTEGER NOT NULL,
  album_id INTEGER NOT NULL
);
