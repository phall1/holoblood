"""Refresh with `python3 maritime/sanctions.py` (standard library only).

Subset of the UK Sanctions List: primary Ship records under the Russia
regulations whose UK Statement of Reasons cites carrying Russian-origin
oil/products. `reason` is the matching excerpt (whitespace normalized),
not a finding of current activity. `reference` is the UK Unique ID, `date`
is Date Designated (DD/MM/YYYY converted to ISO), not Last Updated or the
date of a voyage. `flag` is Current believed flag of ship as listed, not
independently verified. Blank means unreported. `fetched` is retrieval UTC.
`reportDate` is the date printed in the UK CSV header.
No ownership, nationality or other association is inferred from a listing.
"""

import csv
import io
import json
import re
from datetime import datetime, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen

SOURCE = "https://sanctionslist.fcdo.gov.uk/docs/UK-Sanctions-List.csv"
OUTPUT = Path(__file__).parent / "data" / "sanctions.json"
REGIME = "The Russia (Sanctions) (EU Exit) Regulations 2019"
OIL = re.compile(
    r"\bcarrying oil (?:or|and/or) oil(?:[- ]related)? products "
    r"that originated in Russia from (?:a place in )?Russia to a third country\b",
    re.IGNORECASE,
)


def valid_imo(imo):
    if not re.fullmatch(r"[1-9][0-9]{6}", imo):
        return False
    total = sum(int(digit) * (7 - i) for i, digit in enumerate(imo[:6]))
    return total % 10 == int(imo[-1])


def vessel(row):
    if row["Designation Type"] != "Ship" or row["Regime Name"] != REGIME:
        return None
    if row["Name type"].strip().lower() != "primary name":
        return None
    reason = OIL.search(" ".join(row["UK Statement of Reasons"].split()))
    if not reason:
        return None
    imo = re.sub(r"^IMO\s*", "", row["IMO number"].strip(), flags=re.I)
    reference = row["Unique ID"].strip()
    name = row["Name 6"].strip()
    if not valid_imo(imo) or not reference or not name:
        raise ValueError(f"Invalid vessel identity: {reference} / {imo}")
    date = row["Date Designated"].strip()
    return {
        "imo": imo,
        "name": name,
        "reference": reference,
        "regime": REGIME,
        "date": datetime.strptime(date, "%d/%m/%Y").date().isoformat() if date else "",
        "flag": row["Current believed flag of ship"].strip(),
        "reason": reason.group(),
    }


def report(stream):
    header = stream.readline().strip()
    if not header.startswith("Report Date:"):
        raise ValueError("Unexpected UK list header")
    raw_date = header.removeprefix("Report Date:").strip()
    date_format = "%d/%m/%Y" if "/" in raw_date else "%d-%b-%Y"
    report_date = datetime.strptime(raw_date, date_format).date().isoformat()
    ships = {}
    for row in csv.DictReader(stream):
        ship = vessel(row)
        if ship is None:
            continue
        # Repeat rows can differ only in excluded fields such as previous flags.
        if ships.setdefault(ship["imo"], ship) != ship:
            raise ValueError(f"Conflicting listings for IMO {ship['imo']}")
    if not ships:
        raise ValueError("No qualifying ships; check UK export format and wording")
    return report_date, sorted(ships.values(), key=lambda ship: ship["reference"])


def vessels(stream):
    return report(stream)[1]


def main(url=SOURCE):
    with urlopen(url, timeout=60) as response:
        report_date, ships = report(io.TextIOWrapper(response, encoding="utf-8-sig", newline=""))
    snapshot = {
        "source": SOURCE,
        "reportDate": report_date,
        "fetched": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "title": "UK Sanctions List — Russian-origin oil carriage",
        "attribution": ("UK Sanctions List, Foreign, Commonwealth & Development Office. "
                        "Contains public sector information licensed under the Open Government Licence v3.0."),
        "license": "https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/",
        "changes": ("Selected primary Russia regime ship listings citing Russian-origin oil carriage; "
                    "extracted matching text, normalized whitespace, IMOs and dates, and deduplicated by IMO."),
        "vessels": ships,
    }
    if url != SOURCE:
        snapshot["archive"] = url
    OUTPUT.parent.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=OUTPUT.parent) as directory:
        temporary = Path(directory) / OUTPUT.name
        temporary.write_text(json.dumps(snapshot, ensure_ascii=False, separators=(",", ":")) + "\n",
                             encoding="utf-8")
        temporary.replace(OUTPUT)
    print(f"Wrote {len(ships)} ships to {OUTPUT}")


if __name__ == "__main__":
    main()
