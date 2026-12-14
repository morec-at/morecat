CREATE TABLE drafts (
    article_id text PRIMARY KEY,
    title text NOT NULL,
    body text NOT NULL,
    sequence bigint NOT NULL
);
