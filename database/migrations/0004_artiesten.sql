-- Artiesten van Discogs (0.13.0), op hun Discogs-nummer. Een artiest blijft staan als zijn albums weg zijn.
CREATE TABLE artiesten (
  discogs_id INTEGER PRIMARY KEY,
  naam TEXT NOT NULL,
  -- Wikipedia: wanneer het artikel is opgezocht (NULL: nog niet) en wat er is gevonden. Zonder taal: geen artikel.
  wiki_gezocht TEXT,
  wiki_taal TEXT NOT NULL DEFAULT '',
  wiki_titel TEXT NOT NULL DEFAULT '',
  wiki_tekst TEXT NOT NULL DEFAULT ''
);
-- Welke artiesten op een album staan, in de volgorde van Discogs. Een album met een Discogs-nummer zonder rijen hier
-- en zonder rij in artiesten_onbekend wordt nog aangevuld.
CREATE TABLE release_artiesten (
  release_id INTEGER NOT NULL REFERENCES releases(id) ON DELETE CASCADE,
  plek INTEGER NOT NULL,
  artiest_id INTEGER NOT NULL REFERENCES artiesten(discogs_id),
  PRIMARY KEY (release_id, plek)
);
CREATE INDEX release_artiesten_artiest ON release_artiesten(artiest_id);
-- Albums waarvoor Discogs geen artiesten gaf, of die daar niet meer bestaan; die worden niet opnieuw gevraagd.
CREATE TABLE artiesten_onbekend (
  release_id INTEGER PRIMARY KEY REFERENCES releases(id) ON DELETE CASCADE
);
