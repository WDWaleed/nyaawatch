# API notes

Facts confirmed against the real services in M2.1 (2027-02-14). Fixtures in `tests/fixtures/` are hand-trimmed copies of the responses described here; where a fixture is synthetic, it says so below. A fixture of a real response beats this text, and this text beats the plan.

## MyAnimeList API v2 (`https://api.myanimelist.net/v2`)

### Authentication: a Client ID alone is enough for a public list

| Request | Result |
|---|---|
| `GET /users/{name}/animelist` with `X-MAL-CLIENT-ID` | `200` |
| `GET /users/@me/animelist` with `X-MAL-CLIENT-ID` | `401`, `WWW-Authenticate: Bearer error="invalid_token"`, body `{"error":"invalid_token"}` (`@me` needs a user token) |
| no `X-MAL-CLIENT-ID` header | `403`, `{"message":"","error":"forbidden"}` |
| a client id that does not exist | `400`, `{"message":"Invalid client id","error":"bad_request"}` |
| an unknown user name | `404`, `{"message":"","error":"not_found"}` |
| `status=nope` (not a status) | `400`, `{"message":"","error":"bad_request"}` |
| `fields=nope` (not a field) | `200`, the unknown field is silently ignored |

So D6's assumption holds: no OAuth login, no XML import and no fallback is needed. Error bodies are JSON `{"error": <code>, "message": <text>}`; the message is often empty, so the client maps the HTTP status to a friendly text and does not rely on the body.

**Not verified:** what a *private* list returns. No private list was available to test. MAL's documentation describes `403` for forbidden access, so the client treats `403` after a valid client id as "private list or access refused" and says how to make the list public. Re-check if a user reports a different answer.

### Rate limits

No response carried a rate-limit header (`X-RateLimit-*`, `Retry-After`), no `429` was seen, and MAL publishes no numbers. D6's pacing stays: 1.1 s between requests, honour `429` and `Retry-After` if one ever arrives. About 15 requests were made in a few minutes during the spike without any push-back.

### `GET /users/{name}/animelist`

Query used by the client: `status=<watching|completed|on_hold|dropped|plan_to_watch>` (optional), `fields=list_status,num_episodes,status,alternative_titles`, `nsfw=true`, `limit=100` (the documentation allows up to 1000), `offset`.

```json
{
  "data": [
    {
      "node": {
        "id": 21,
        "title": "One Piece",
        "main_picture": { "medium": "…", "large": "…" },
        "num_episodes": 0,
        "status": "currently_airing",
        "alternative_titles": { "synonyms": ["…"], "en": "One Piece", "ja": "…" }
      },
      "list_status": {
        "status": "watching",
        "score": 0,
        "num_episodes_watched": 3,
        "is_rewatching": false,
        "updated_at": "2026-01-01T00:00:00+00:00",
        "start_date": "2026"
      }
    }
  ],
  "paging": { "next": "https://api.myanimelist.net/v2/users/…/animelist?offset=2&…" }
}
```

- `paging` is `{}` on the last page and carries `next` (a complete URL, which already holds the query) when more follow. The client follows `next` and never builds offsets itself. A list of about 90 entries came back in one page at `limit=100`.
- `node.status` values seen: `finished_airing` and `currently_airing`; MAL's documentation also lists `not_yet_aired`.
- `node.num_episodes` was present on every entry. `0` means "unknown": a long-running show that is still airing (One Piece) has `num_episodes: 0`.
- `alternative_titles` always has the three keys `synonyms` (a list, often empty), `en` (a string, `""` when there is no English title) and `ja`.
- `list_status` carries a start and finish date only sometimes, and the date may be partial (`"2024"`, a bare year, was seen). Parse dates leniently or not at all; nyaawatch needs only `status` and `num_episodes_watched`.
- The list fixtures are assembled from public anime pages (`GET /anime/{id}` returns the same `node` shape) with neutral placeholder `list_status` values; they contain nothing from any real user's list. `mal_animelist_empty.json` is the answer for a status with no entries.

### `GET /anime/{id}?fields=broadcast,status,num_episodes,alternative_titles,start_season`

```json
{ "id": 61987, "title": "Kusuriya no Hitorigoto 3rd Season", "status": "currently_airing", "num_episodes": 12,
  "broadcast": { "day_of_the_week": "friday", "start_time": "23:00" },
  "start_season": { "year": 2026, "season": "fall" } }
```

- `broadcast.day_of_the_week` is an English weekday in lower case; `start_time` is `HH:MM` in **JST**. This is what D18 suggests as a manual schedule.
- `broadcast` is absent for titles that have none (a film: `mal_anime_no_broadcast.json`). A finished show still carries its old broadcast (the first season of the same series: `sunday`, `01:05`). The time can be after midnight, so the weekday is the day of that listed time in JST, which is not always the evening before.
- Every request also returns `main_picture`; ignore it.

## AniList GraphQL (`https://graphql.anilist.co`)

### Rate limit

`X-RateLimit-Limit: 30` and `X-RateLimit-Remaining` on every response (the documentation says 90 normally and 30 while the API is degraded, and it was 30 on 2027-02-14). A `429` has `Retry-After` (seconds) and `X-RateLimit-Reset`; its body is `{"data":null,"errors":[{"message":"Too Many Requests.","status":429}]}` (`anilist_error_429_synthetic.json` is that body from the documentation, because a `429` cannot be provoked politely). A burst limiter exists on top; persistent disregard of `Retry-After` can get an IP blocked. About 25 requests were made at 2.2 s spacing without a `429`.

### Looking a show up

```graphql
query ($idMal: Int, $id: Int) {
  Media(idMal: $idMal, id: $id, type: ANIME) {
    id idMal title { romaji english native } synonyms status format episodes
    nextAiringEpisode { episode airingAt }
  }
}
```

- `idMal` and `id` give the same object. Do **not** request `timeUntilAiring`: it changes every second and makes identical lookups differ.
- `status` is `RELEASING`, `FINISHED` or `NOT_YET_RELEASED`. `episodes` is `null` for a long-running show (One Piece) and for an unannounced count. `nextAiringEpisode` is `null` for finished and for not-yet-scheduled shows. `idMal` can be `null` for shows MAL does not list. `title.english` can be `null`. `synonyms` is a list of strings in many scripts; only Latin-script ones can match a release name (D32).
- Unknown id: HTTP `404`, `{"errors":[{"message":"Not Found.","status":404,"locations":[…]}],"data":{"Media":null}}`. Invalid query: HTTP `400`, `{"errors":[{"message":"Cannot query field \"nope\" on type \"Media\"…"}]}`. GraphQL errors carry a `message` and usually a `status`; the client reads `errors` before `data`.

### Reading the schedule: use the top-level query, newest first

The nested `Media.airingSchedule` list is a poor fit: **it returns 25 nodes per page whatever `perPage` asks for**, and for a long-running show it needs 20 requests (One Piece), which cannot fit into the 60 s refresh budget at 30 requests a minute. The top-level query is better:

```graphql
query ($mediaId: Int, $page: Int) {
  Page(page: $page, perPage: 50) {
    pageInfo { currentPage lastPage hasNextPage }
    airingSchedules(mediaId: $mediaId, sort: TIME_DESC) { episode airingAt }
  }
}
```

- It honours `perPage` up to 50 (the nested list does not) and sorts newest first with `TIME_DESC`: future episodes come first, then past ones in descending order.
- So the client pages from the newest end and **stops as soon as a node has `episode` below the lowest episode it needs** (`first_episode`, D20), or `hasNextPage` is false. For a show that is being tracked from its next airing episode that is one page of 50, not twenty.
- `pageInfo.total` is not reliable (One Piece reports `5000` and `lastPage: 100`, the nested list reported `500`); follow `hasNextPage` only. `airingAt` is unix seconds (UTC).
- A show with no schedule yet answers `{"airingSchedules": []}` with `hasNextPage: false` (`anilist_schedule_none.json`); a finished show lists all of its past episodes.
- `airingAt_greater` (a lower time bound) also works, but newest-first paging needs no bound and also serves a first import with `after_watched`.

### Searching by title (manual adds)

`Page(perPage: 5) { media(search: $q, type: ANIME, sort: SEARCH_MATCH) { id idMal title { romaji english } status format episodes } }`. A search for "Kusuriya no Hitorigoto" returns the three seasons, a spin-off and a film in match order (`anilist_search.json`); `idMal` can be `null`.

## Nyaa RSS (`https://nyaa.si/?page=rss`)

Observed on 2027-02-14 against the live site; `tests/fixtures/nyaa_rss_sample.xml` is a trimmed real result (10 of 75 items for one airing show) and `tests/fixtures/nyaa_magnet_sample.txt` a real magnet link.

### Query parameters and result size

- `q` search terms, `c=1_2` (Anime, English-translated), `f` filter (`0` none, `2` trusted only; `1` is "no remakes"). `page=rss` selects the feed.
- **The sort parameters do nothing.** Four variants (`s=seeders&o=desc`, `s=id&o=desc`, `s=seeders&o=asc`, and none) returned byte-identical result lists. The feed is always **newest first** (ids descending), which is the order wanted: the episode that just aired is at the top. D9 therefore sends neither `s` nor `o`.
- **At most 75 items per response and no pagination.** A broad query is cut at the 75 newest matches, so the newest episode is always inside the window, however many older releases exist.
- A **group name in `q` narrows the result** (a show query: 75 items without a group, 12 with `Judas`, 45 with `ToonsHub`). A typo returns 0 items: there is no fuzzy matching.
- `f=2` (trusted only) removed every release of the sample show for the owner's groups: **`Judas` and `ToonsHub` are not trusted uploaders** (`nyaa:trusted` is `No`), whereas `SubsPlease` and `Erai-raws` are (`Yes`). `trusted_only = true` in the config would therefore exclude those groups' releases.
- The feed also accepts `&magnets`, which turns each item's `<link>` into a magnet link instead of a `.torrent` URL (seen during the plan audit); nyaawatch builds the magnet itself from `infoHash` instead (D11).

### The OR operator (D19)

- `("Tensei shitara Ken deshita"|"Reincarnated as a Sword") 1080p` works: quoted phrases joined by `|`. It returned a mix of releases under either title (the results of the two single-title queries together are about 97 items, so the 75-item window is shared, newest first).
- Parentheses are **not needed**: `"A"|"B" 1080p` returned exactly the same ids as `("A"|"B") 1080p`, so the OR binds only the two quoted phrases and the resolution is an extra required word. D19 keeps the parentheses for clarity.
- **Quote every title.** An unquoted `(A B C|D E F)` is not read as two phrases and returns different results.
- A group word in front, `Judas ("A"|"B") 1080p`, gave the same 12 items as `Judas A 1080p`.

### Items

```xml
<rss xmlns:atom="http://www.w3.org/2005/Atom" xmlns:nyaa="https://nyaa.si/xmlns/nyaa" version="2.0">
  <channel> <title>…</title> <description>…</description> <link>https://nyaa.si/</link> …
    <item>
      <title>[Judas] Tensei shitara Ken deshita (Reincarnated as a Sword) - S02E12 [1080p][HEVC x265 10bit][Eng-Subs] (Weekly)</title>
      <link>https://nyaa.si/download/2198083.torrent</link>
      <guid isPermaLink="true">https://nyaa.si/view/2198083</guid>
      <pubDate>Wed, 16 Dec 2026 15:59:26 -0000</pubDate>
      <nyaa:seeders>218</nyaa:seeders> <nyaa:leechers>…</nyaa:leechers> <nyaa:downloads>…</nyaa:downloads>
      <nyaa:infoHash>d6f4a3fb1048eb4c2009f019bae1d8ba53cc8427</nyaa:infoHash>
      <nyaa:categoryId>1_2</nyaa:categoryId> <nyaa:category>Anime - English-translated</nyaa:category>
      <nyaa:size>1.3 GiB</nyaa:size> <nyaa:comments>0</nyaa:comments>
      <nyaa:trusted>No</nyaa:trusted> <nyaa:remake>No</nyaa:remake>
      <description>…</description>
    </item>
```

- Namespace URI `https://nyaa.si/xmlns/nyaa` (prefix `nyaa`). `link` is the `.torrent` download URL (`200`, `application/x-bittorrent`), `guid` is the torrent's page URL, `view` id = the number at its end.
- `nyaa:infoHash` is **lower-case, 40 hex characters** on every item. `nyaa:size` is text such as `1.3 GiB` or `533.1 MiB` (binary units). `nyaa:trusted` and `nyaa:remake` are `Yes` or `No`. `pubDate` is RFC 2822 with the zone written `-0000`. `description` is HTML (or just `.`) and is not needed.
- Titles may contain any script and `&amp;`-style entities; the fixture is UTF-8.

### Magnet link and trackers (D11)

Taken from the torrent's own page (`https://nyaa.si/view/2198083`, one `magnet:` link on the page); its `btih` equals the RSS `infoHash`:

```
magnet:?xt=urn:btih:<infoHash>&dn=<url-encoded title>&tr=<tracker>&tr=<tracker>…
```

Trackers, in this order (all five are on every magnet seen):

```
http://nyaa.tracker.wf:7777/announce
udp://open.stealth.si:80/announce
udp://tracker.opentrackr.org:1337/announce
udp://exodus.desync.com:6969/announce
udp://tracker.torrent.eu.org:451/announce
```

This list is the default for the magnets nyaawatch builds (`torrent/magnet.rs`, M4.1): `xt` from `infoHash`, `dn` from the title (percent-encoded), one `tr` per tracker. Nyaa's own `.torrent` URL stays the fallback (D11).

### What release titles look like (for the parser, M3.3, and the selector, M3.4)

One airing show, its newest two episodes (about twenty releases from many uploaders):

| Style | Example |
|---|---|
| Owner's group 1 | `[Judas] Romaji (English) - S02E12 [1080p][HEVC x265 10bit][Eng-Subs] (Weekly)` (also `[Multi-Subs]`, `[Dual-Audio][Multi-Subs]`, and a `v2` suffix after the tags) |
| Owner's group 2 | `[ToonsHub] English S02E12 1080p ADN WEB-DL AAC2.0 H.264 (Romaji, Multi-Subs)`; the tags sit inside the trailing parentheses (`Multi-Subs`, `Dual-Audio`, `English-Sub`), and `DUAL` or `MULTi` can also appear as a bare token; several ToonsHub releases of one episode exist (different platforms) |
| Others | `[SubsPlease] Romaji S2 - 12 (1080p) [hash].mkv`, `[Erai-raws] Romaji II - 12 [1080p …]`, `[Isekai] Romaji Season 2 - 12 (…)`, `[Doomdos] - Romaji - S02E12 […]`, a name with no bracketed group that ends in `-VARYG` |
| Batch | `[Prejudice-Studio] … S2 [01-12][…]` (a range in square brackets) |

- **Season and episode forms seen:** `S02E12`, `S2 - 12`, `Season 2 - 12`, `II - 12` (a Roman numeral for the season), `- 12`, and `(… 2nd Season, …)` in a parenthesised alias. The episode number is per season in most of them, which matches AniList's separate entries per season.
- **Both languages appear:** romaji first for `Judas` and `SubsPlease`, English first for `ToonsHub`. A release can carry the other name in parentheses or after a `|`. This is why every title of the show goes into one query (D19) and every title into the matching (D32).
- **Apostrophes are dropped in some names** (`Returner's` becomes `Returners`), so the title normalisation must delete apostrophes rather than turn them into spaces, or the tokens will not match (M3.4).
- Tags seen so far: `Dual-Audio`, `Multi-Subs`, `Eng-Subs`, `English-Sub`, `DUAL`, `MULTi`. M3.2 records which spellings the feed searches for.
### Search terms: what the live checks showed (M3.2)

- **Tags are searched as quoted phrases in an OR group.** Unquoted `dual audio` finds `Dual-Audio` and `Dual Audio` but not `DualAudio`; the quoted phrase `"Dual Audio"` finds almost only the spaced spelling and `"Dual-Audio"` only the hyphenated one; `dualaudio`, `multisub` and `"Multiple Subtitles"` each find only their own spelling. An OR group of the quoted spellings finds all of them in one request: `("Dual-Audio"|"Dual Audio"|"DualAudio")` and `("Multi-Subs"|"Multi Subs"|"MultiSub"|"MultiSubs"|"Multiple Subtitles")`. A bare `DUAL` or `MULTi` token (ToonsHub) is not a tag in D30 and is not searched for. Over the whole site the newest releases carry `Dual-Audio` (most), `Dual Audio`, `DualAudio`, `Multi-Subs` (most), `Multi Subs`, `MultiSub(s)` and `Multiple Subtitle(s)`; `Dual_Audio` was never seen.
- **Apostrophes are significant inside a phrase and releases use both spellings:** `"Returner's Magic"` found 73 releases, `"Returners Magic"` found 35, `"Returner s Magic"` found none. A title with an apostrophe therefore becomes two phrases, one keeping it and one deleting it.
- **A leading article breaks an adjacent-phrase search.** `The Returner's Magic Should Be Special` (AniList's English title) found **0** releases, because uploaders write `A Returners Magic Should Be Special` or no article at all; without the article the same query found 75. A leading `The`, `A` or `An` is dropped from every phrase (when two words remain).
- **Punctuation:** replacing it with spaces is the safest default. Uploaders differ (`Re:Zero`, `Re Zero` and `ReZero` each return a different set, `Judas` writes `ReZero`), and a colon inside a quoted phrase makes the match unreliable (`"Mushoku Tensei: Isekai Ittara Honki Dasu"` returned unrelated releases of the series, the colon-free phrase returned the right 16). A title that an uploader spells with the punctuation deleted is a case for an alias or a `search_query` override.
- **Stray quotes break a query**, so `"` and `|` are removed from titles, groups and resolutions before they are used.
- **Length:** a query of 810 characters (13 phrases) was answered normally; no limit was found. The client keeps queries to 700 characters (dropping the last titles) to stay far from any limit.
- A title with no Latin letter or digit (a native-script title) cannot match a Latin release name and is not searched for.
## Consequences for the plan

- D6: confirmed as written; no fallback is needed. Not confirmed: the answer for a private list (see above).
- D8, M2.2, M2.4: the schedule is read with the top-level `airingSchedules` query, newest first, stopping at the lowest episode needed. The nested list is not used. This adds one lookup request per refresh (the `Media` query for titles, status and next episode) and one or two schedule requests. The client's methods therefore take the lowest episode needed (`min_episode`) as an argument; this is recorded in `docs/decisions.md`.
- Fixtures: `tests/fixtures/mal_*` and `anilist_*` (24 files). `mal_anime_broadcast.json` is a currently airing show, `mal_anime_no_broadcast.json` a film, `anilist_media_finished.json` and `anilist_schedule_finished.json` a finished show with its whole past schedule, `anilist_media_no_schedule.json` and `anilist_schedule_none.json` an announced show without a schedule, and `anilist_schedule_onepiece_p1.json` / `_p2.json` two pages of a long-running show.
- D9: confirmed: the sort parameters are ignored, 75 newest items, no pagination.
- D19: confirmed: one request can carry every title as quoted phrases joined by `|` (parentheses optional); the fallback of one title per attempt is not needed.
- D11: the five trackers above are the default tracker list.
- Release names vary widely between uploaders (season markers, Roman numerals, both name orders, tags in brackets or parentheses, bare `DUAL`/`MULTi` tokens), so the parser (M3.3) and the selector (M3.4) must handle at least the forms in the table above.
- The owner's groups (`Judas`, `ToonsHub`) are not trusted uploaders, so `trusted_only` must stay `false` for them.
- D19 and D30: a title becomes one or two phrases (apostrophe kept and deleted), without a leading article and with punctuation as spaces; a required tag is an OR group of its quoted spellings; the whole query is at most 700 characters.
