#!/usr/bin/env python3
"""Refresh the small public-domain Earth and USGS Moon atlas datasets (stdlib only)."""
import json
import urllib.request
import zipfile
import io
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent / "data"
EARTH_URL = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/ne_110m_land.geojson"
MOON_URL = "https://asc-planetarynames-data.s3.us-west-2.amazonaws.com/MOON_nomenclature_center_pts.kmz"
# Named, visually recognizable features chosen to span maria, basins, and craters.
FEATURES = {"Mare Imbrium", "Mare Serenitatis", "Mare Tranquillitatis", "Mare Crisium", "Oceanus Procellarum", "Mare Nubium", "Tycho", "Copernicus", "Kepler", "Aristarchus", "Plato", "Clavius", "Ptolemaeus", "Mare Orientale", "Aitken"}
NS = {"k": "http://www.opengis.net/kml/2.2"}

def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": "viz-lang-atlas-data-refresh/1.0"})
    with urllib.request.urlopen(req, timeout=90) as response:
        return response.read()

def main():
    HERE.mkdir(parents=True, exist_ok=True)
    earth = json.loads(get(EARTH_URL))
    (HERE / "earth-land-110m.geojson").write_text(json.dumps(earth, separators=(",", ":")) + "\n", encoding="utf-8")
    kmz = zipfile.ZipFile(io.BytesIO(get(MOON_URL)))
    root = ET.fromstring(kmz.read("MOON_nomenclature_center_pts.kml"))
    features = []
    for pm in root.findall(".//k:Placemark", NS):
        name = pm.findtext("k:name", default="", namespaces=NS)
        if name not in FEATURES:
            continue
        fields = {el.attrib["name"]: el.text for el in pm.findall(".//k:SimpleData", NS)}
        coords = pm.findtext(".//k:Point/k:coordinates", default="", namespaces=NS).split(",")
        lon = float(fields["center_lon"])
        if lon > 180: lon -= 360
        lat = float(fields["center_lat"])
        features.append({"name": name, "type": fields["type"], "latitude_deg": lat, "longitude_deg_east": lon,
          "diameter_km": float(fields["diameter"]), "frame": "Moon IAU/LOLA 2011; planetocentric latitude, east longitude",
          "approval": fields["approval"], "approval_date": fields["approvaldt"], "origin": fields["origin"],
          "quadrangle": fields["quad_name"], "source_url": fields["link"]})
    missing = FEATURES - {f["name"] for f in features}
    if missing: raise RuntimeError("USGS feed missing selected names: " + ", ".join(sorted(missing)))
    features.sort(key=lambda x: x["name"])
    for f in features:
        if not (-90 <= f["latitude_deg"] <= 90 and -180 <= f["longitude_deg_east"] <= 180 and f["diameter_km"] > 0):
            raise ValueError("invalid lunar coordinates/diameter: " + f["name"])
    payload = {"body": "Moon", "coordinate_frame": "IAU/LOLA 2011; planetocentric latitude, east longitude", "longitude_range": "-180..180 degrees east", "units": {"coordinates": "degrees", "diameter": "km"}, "source": "USGS Gazetteer of Planetary Nomenclature Moon center-points KMZ", "features": features}
    (HERE / "moon-features.json").write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    apollo = {"body": "Moon", "coordinate_frame": "NASA NSSDC, planetocentric Mean Earth/Polar Axis, DE421; east longitude", "units": {"coordinates": "degrees"}, "source": "https://nssdc.gsfc.nasa.gov/planetary/lunar/lunar_sites.html", "sites": [
      {"mission": "Apollo 11", "site": "Lunar Module", "latitude_deg": 0.67416, "longitude_deg_east": 23.47314},
      {"mission": "Apollo 12", "site": "Lunar Module", "latitude_deg": -3.0128, "longitude_deg_east": -23.4219},
      {"mission": "Apollo 14", "site": "Lunar Module", "latitude_deg": -3.64589, "longitude_deg_east": -17.47194},
      {"mission": "Apollo 15", "site": "Lunar Module", "latitude_deg": 26.13239, "longitude_deg_east": 3.63330},
      {"mission": "Apollo 16", "site": "Lunar Module", "latitude_deg": -8.9734, "longitude_deg_east": 15.5011},
      {"mission": "Apollo 17", "site": "Lunar Module", "latitude_deg": 20.1911, "longitude_deg_east": 30.7723}
    ]}
    (HERE / "apollo-sites.json").write_text(json.dumps(apollo, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {len(earth['features'])} land features and {len(features)} lunar features")

if __name__ == "__main__": main()
