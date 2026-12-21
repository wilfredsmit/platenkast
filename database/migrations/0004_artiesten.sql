-- Artiesten van Discogs (0.13.0), op hun Discogs-nummer. Een artiest blijft staan als zijn albums weg zijn.
CREATE TABLE artiesten (
  discogs_id INTEGER PRIMARY KEY,
  naam TEXT NOT NULL
);
-- Welke artiesten op een album staan, in de volgorde van Discogs. Een album met een Discogs-nummer
-- zonder rijen hier is nog niet aangevuld.
CREATE TABLE release_artiesten (
  release_id INTEGER NOT NULL REFERENCES releases(id) ON DELETE CASCADE,
  plek INTEGER NOT NULL,
  artiest_id INTEGER NOT NULL REFERENCES artiesten(discogs_id),
  PRIMARY KEY (release_id, plek)
);
CREATE INDEX release_artiesten_artiest ON release_artiesten(artiest_id);
