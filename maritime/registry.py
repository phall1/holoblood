"""Refresh with `python3 maritime/registry.py` (Python 3.9+, standard library).

OFAC ProfileRelationship labels are verbatim, in From → To order. An Entity
is an organization, not necessarily a commercial firm or a beneficial owner.
The reference identifies the XML relationship and vessel; company_id is the
destination OFAC Profile ID. Listing dates are not relationship start dates.
"""

import json
import re
import xml.etree.ElementTree as ET
from collections import defaultdict
from datetime import date, datetime, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen

SOURCE = "https://sanctionslistservice.ofac.treas.gov/api/PublicationPreview/exports/SDN_ADVANCED.XML"
OUTPUT = Path(__file__).with_name("data") / "registry.json"


def registration(doc):
    # OFAC IDRegDocType 1626: Vessel Registration Identification.
    # Validity 2 explicitly denotes a fraudulent document.
    if doc.get("IDRegDocTypeID") != "1626" or doc.get("ValidityID") != "1":
        return None
    match = re.fullmatch(r"IMO\s+([1-9][0-9]{6})", doc.findtext("IDRegistrationNo", "").strip())
    if not match:
        return None
    imo = match[1]
    total = sum(int(digit) * weight for digit, weight in zip(imo, range(7, 1, -1)))
    return imo if total % 10 == int(imo[-1]) else None


def start_date(link):
    start = link.find("DatePeriod[@CalendarTypeID='1']/Start[@Approximate='false']")
    if start is None:
        return ""
    parts = [start.findtext("From/" + key) for key in ("Year", "Month", "Day")]
    if not all(parts) or parts != [start.findtext("To/" + key) for key in ("Year", "Month", "Day")]:
        return ""
    return date(*map(int, parts)).isoformat()


def records(stream):
    """Stream OFAC v3 sections in document order, releasing large subtrees."""
    for event, node in ET.iterparse(stream, events=("start", "end")):
        if event == "start":
            node.tag = node.tag.rsplit("}", 1)[-1]
        elif node.tag in {"RelationType", "IDRegDocument", "Profile", "ProfileRelationship"}:
            yield node
            node.clear()
        elif node.tag in {"Location", "DistinctParty", "SanctionsEntry"}:
            node.clear()


def profiles(profile, registrations, vessels, entities):
    identity = profile.find("Identity[@Primary='true'][@False='false']")
    if identity is None:
        return
    name = identity.findtext("Alias[@Primary='true']/DocumentedName/DocumentedNamePart/NamePartValue")
    if not name:
        return
    # PartySubType 3 is Entity (PartyType 2); subtype 4 is Individual.
    if profile.get("PartySubTypeID") == "3":
        entities[profile.attrib["ID"]] = name
    elif profile.get("PartySubTypeID") == "1":  # Vessel
        numbers = registrations.get(identity.attrib["ID"], set())
        if len(numbers) == 1:
            vessels[profile.attrib["ID"]] = (name, next(iter(numbers)))


def edges(stream):
    registrations = defaultdict(set)
    vessels, entities, relations = {}, {}, {}
    for node in records(stream):
        if node.tag == "RelationType":
            relations[node.attrib["ID"]] = node.text
        elif node.tag == "IDRegDocument":
            if imo := registration(node):
                registrations[node.attrib["IdentityID"]].add(imo)
        elif node.tag == "Profile":
            profiles(node, registrations, vessels, entities)
        elif node.get("Former") == "false":
            vessel = node.attrib["From-ProfileID"]
            company = node.attrib["To-ProfileID"]
            if vessel in vessels and company in entities:
                name, imo = vessels[vessel]
                yield {
                    "imo": imo, "name": name, "company": entities[company],
                    "company_id": company, "relation": relations[node.attrib["RelationTypeID"]],
                    "reference": f"OFAC ProfileRelationship {node.attrib['ID']} (Profile {vessel})",
                    "date": start_date(node),
                }


def main():
    with urlopen(SOURCE, timeout=60) as response:
        rows = sorted(edges(response), key=lambda row: (row["imo"], row["company_id"]))
    if not rows:
        raise ValueError("No qualifying OFAC relationships; keeping previous snapshot")
    snapshot = {
        "title": "US Treasury OFAC SDN — vessel-to-entity relationships",
        "source": SOURCE,
        "fetched": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "edges": rows,
    }
    OUTPUT.parent.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=OUTPUT.parent) as directory:
        temporary = Path(directory) / OUTPUT.name
        temporary.write_text(json.dumps(snapshot, ensure_ascii=False, separators=(",", ":")) + "\n",
                             encoding="utf-8")
        temporary.replace(OUTPUT)
    print(f"{len(rows)} OFAC relationships written to {OUTPUT}")


if __name__ == "__main__":
    main()
