# Maritime data

Four public-record snapshots, joined into one graph of ships, ports, companies and designations:

```sh
holo -s baltic run --maritime maritime/data examples/baltic.json
holo -s baltic show --linked
holo describe maritime
```

Each file has `title`, `source`, `fetched` and one array: `ais.vessels`, `sanctions.vessels`,
`registry.edges` or `ports.ports`. AIS points are `[Unix seconds, longitude, latitude]` in ascending
time. Replace a file with newer data in the same shape to refresh it.

## Reading it

- `imo:` joins use a validated seven-digit IMO. AIS identities and positions are self-reported. The
  sample covers Baltic cargo and tanker reports only. A gap or a missing listing does not establish
  safety, evasion or absence.
- A listing is not an AIS fix, and being near a port is not a port call.
- Links are documentary: vessel to designation to regime, and vessel to company. None implies a
  current business relationship.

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
  Coordinates rounded and duplicate
  identifiers resolved. Includes terminals and inland ports.
