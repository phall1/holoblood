# Maritime Observatory

Run from the HoloRune root with the current `holo` binary and Node.js 20+.
The CLI sends the inputs to the same JavaScript model used in the browser.
Node needs no npm packages for this. The page includes every input record
available at the knowledge cutoff and works directly from disk.

```sh
holo describe observe
holo observe -o observatory.html
holo observe --from designation:RUS2187 --to company:56398 -o path.html
holo observe --from designation:RUS2187 --to company:56398 --exclude registry
```

The second page starts at **RUS2187 → BODHI → Erst Group LTD**. The UK
listing supplies the first link. OFAC ProfileRelationship 24076 says
“Property in the interest of”. Excluding the registry removes this path.
To reproduce interactively, choose All entities, search `designation:RUS2187`,
select it, choose Relationships and Start path here, then search `company:56398`
and select it. Export evidence saves the records, query, observation cutoff,
and path as JSON. Treat exported files as copies of the full dataset.

## Export a filtered offline copy

Use a trusted local POSIX account, protected directories and a trusted
`holo` binary and Node installation. This example grants the current UID
access to port snapshots less than one year old:

```sh
umask 077
mkdir -p target/private
printf '{"operators":{"uid:%s":{"ports":{"read":true,"max_age_seconds":31536000}}}}\n' "$(id -u)" > target/private/grants.json
python3 maritime/scoped.py --audit target/private/trail init
python3 maritime/scoped.py --audit target/private/trail export \
  --policy target/private/grants.json --data maritime/data \
  --holo target/debug/holo target/private/ports.html
python3 maritime/scoped.py --audit target/private/trail verify
```

`ais`, `ports`, `registry` and `sanctions` are independently granted.
Missing or expired grants deny access. Age applies to retrieval and each
AIS fix. Missing, malformed or unreadable inputs can reduce the export;
check `sources` in the receipt. Denied documents become empty placeholders.
The offline page never subscribes to the local feed. Distribute only that
file. Retention limits future exports; it cannot revoke copies or delete raw data.

The audit trail authenticates authorization decisions and file digests.
An authorized decision can precede a failed publication, including when
the output already exists. Store verification heads independently to detect
rollback. Anyone controlling the audit key can forge history. Keep the
launcher, policy, binary, raw snapshots and log outside recipients' control.
This command filters exports for a trusted operator. It does not restrict
direct access through other commands, implement a privileged service or
authenticate network clients. `observe --offline` alone freezes **all**
provided inputs without applying grants.

## Connect the feed

Use Python 3.10+ with its standard library. Keep the tracked snapshots
unchanged by starting from a fresh copy:

```sh
mkdir -p target/observatory-feed
cp maritime/data/*.json target/observatory-feed/
python3 maritime/serve.py observatory.html --data target/observatory-feed --refresh ais --interval 60 --port 18746
```

Open `http://127.0.0.1:18746/`. The local server requests a sample at startup
and 60 seconds after each completed round. The page checks for changed
snapshots every 15 seconds, shows the last observation separately from the
last successful check, and keeps the last usable data on failure. A refresh
rebuilds the indexes, pauses playback, and retains selection by ID if present.
Use Latest to follow incoming observations. Active replay and missing selections
hold updates until Latest. Live AIS requires a matching successful Fintraffic
collection and recent acquisition and fix times (two intervals, capped at
ten minutes). HTTP revalidation alone cannot establish freshness. Collector
retries back off to 16 intervals; browser retries cap at 120 seconds.
This is a loopback service for one
trusted operator. It has no account system. Keep personal and restricted
records out. Stop with Ctrl-C.

For a one-time update use `python3 maritime/ais.py --output target/observatory-feed/ais.json`.
`holo observe --data target/observatory-feed` then inspects that copy.
`python3 maritime/sanctions.py`, `python3 maritime/registry.py` and
`python3 maritime/ports.py` rebuild their respective tracked files.
Review changes before replacing a research snapshot. The UK endpoint can
reject automated requests; the bundled data records the archive URL used.

## Interpretation

- `imo:` joins use a validated seven-digit IMO. Different source names stay
  visible. AIS identities and positions are self-reported. The Baltic sample
  includes cargo and tanker reports from the last hour with unambiguous
  IMO/MMSI metadata. At most 64 sampled fixes within 24 hours are retained
  per currently reporting ship, with the same IMO and MMSI. A gap or missing
  listing does not establish safety, evasion, or absence. No global AIS
  coverage is implied. Map clusters count records. Trails omit segments more
  than 30 minutes apart or implying over 60 knots. These display thresholds
  flag gaps and unexpected jumps for review. Both raw reports are retained.
- The browser clock selects the latest reported fix at or before the cursor.
  `--at UNIX_SECONDS` sets the initial AIS cutoff and restricts documentary
  paths to dated links starting by then (dates start at 00:00 UTC). Undated
  links are excluded. The slider changes AIS and optional derived distances;
  source records and the documentary time filter stay fixed. This is a
  replay of the retained sample, not a reconstruction of delisted entries.
- `--known-at UNIX_SECONDS` freezes the page and removes whole snapshots
  retrieved after that time. The pinned port archive uses capture time.
  These are acquisition times, not first publication times. The CLI can
  report zero records; HTML requires at least one vessel.
- Paths use breadth-first search with undirected traversal, input order for
  ties and source direction preserved in each edge. `--include-regimes`
  permits links via a common legal regime. `--proximity` adds derived links
  to the nearest indexed port within 25 km of a last fix, using spherical
  distance. Neither association implies a business relationship, a port call
  or current cargo. Both are off by default. `--exclude sanctions,registry`
  filters traversal, leaving the underlying records available for inspection.
- `maritime/data` has four JSON documents with `title`, `source`, `fetched`
  and one array: `ais.vessels`, `sanctions.vessels`, `registry.edges` or
  `ports.ports`. AIS points are `[Unix seconds, longitude, latitude]` in
  ascending time. CLI inputs are bounded at 32 MiB per file; the local
  server accepts 16 MiB per snapshot and a 64 MiB page.

## Sources and rights

- [Fintraffic / digitraffic.fi](https://www.digitraffic.fi/en/marine-traffic/)
  · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) ·
  [Terms and limitations](https://www.digitraffic.fi/en/terms-of-service/).
  Sampled, filtered and joined AIS metadata and locations; timestamps converted
  to seconds. No guarantee of accuracy or availability.
- [UK Sanctions List, FCDO](https://www.gov.uk/government/publications/the-uk-sanctions-list).
  Contains public sector information licensed under the
  [Open Government Licence v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/).
  Only primary ship listings with matching Russian-origin oil carriage
  wording are included. Reasons are excerpts; flags are as believed by the
  source. The report date, designation dates and retrieval time differ.
- [US Treasury OFAC SDN advanced XML](https://sanctionslistservice.ofac.treas.gov/api/PublicationPreview/exports/SDN_ADVANCED.XML).
  Vessel-to-entity relationships only. Entity labels do not necessarily
  identify commercial owners. Exact start dates are rare.
- [NGA World Port Index, Pub 150](https://msi.nga.mil/Publications/WPI).
  Pinned mirror and checksum in `ports.py`. Coordinates rounded and duplicate
  identifiers resolved. Includes terminals and inland ports.
- [Natural Earth](https://www.naturalearthdata.com/), public-domain generalized
  land 1:50m. `python3 maritime/coast.py` regenerates the embedded basemap.
  Unsuitable for navigation.

## Local verification

```sh
python3 -m unittest discover -s maritime
node --test maritime/*.test.cjs
node maritime/check.cjs target/debug/holo
```

The last command uses `playwright-core` and Chromium (`CHROMIUM` can override
the executable). It exercises the bundled snapshot and named example IDs.
