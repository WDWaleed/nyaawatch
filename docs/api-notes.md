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

## Consequences for the plan

- D6: confirmed as written; no fallback is needed. Not confirmed: the answer for a private list (see above).
- D8, M2.2, M2.4: the schedule is read with the top-level `airingSchedules` query, newest first, stopping at the lowest episode needed. The nested list is not used. This adds one lookup request per refresh (the `Media` query for titles, status and next episode) and one or two schedule requests. The client's methods therefore take the lowest episode needed (`min_episode`) as an argument; this is recorded in `docs/decisions.md`.
- Fixtures: `tests/fixtures/mal_*` and `anilist_*` (24 files). `mal_anime_broadcast.json` is a currently airing show, `mal_anime_no_broadcast.json` a film, `anilist_media_finished.json` and `anilist_schedule_finished.json` a finished show with its whole past schedule, `anilist_media_no_schedule.json` and `anilist_schedule_none.json` an announced show without a schedule, and `anilist_schedule_onepiece_p1.json` / `_p2.json` two pages of a long-running show.
