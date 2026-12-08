-- One row per install and day (Cloudflare D1).
create table if not exists pings (
  id      text not null,
  day     text not null default (date('now')),
  version text not null,
  os      text not null,
  arch    text not null,
  amp     text,
  primary key (id, day)
);
-- accepted requests a day, for the cap in worker.js
create table if not exists daily (day text primary key, n integer not null);
