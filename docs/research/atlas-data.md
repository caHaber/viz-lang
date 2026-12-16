# Atlas gallery data: Earth and Moon

## Assets

- `viz/examples/atlas/data/earth-land-110m.geojson` — Natural Earth 1:110m land polygons, 127 features, GeoJSON ~135 KiB. The source layer is public domain; this is a direct GeoJSON mirror of the Natural Earth vector release.
- `viz/examples/atlas/data/moon-features.json` — 15 named, IAU-adopted Moon features from USGS Gazetteer nightly center-point KMZ. These are point records (not Earth GeoJSON): feature name/type, center latitude/longitude, approximate diameter, approval and origin metadata, and quadrangle.
- `viz/examples/atlas/data/apollo-sites.json` — six Lunar Module landing positions sourced from NASA NSSDC. Moon coordinates are deliberately separate from Earth data.
- Run `python3 viz/examples/atlas/refresh_data.py` to refresh all assets. It uses only Python standard-library modules and downloads from the Natural Earth GitHub vector repository and USGS Astrogeology's official Gazetteer download. The Moon selection is a fixed editorial list; if an item is removed from the official feed, refresh fails rather than silently omitting it.

## Coordinate and unit conventions

Earth GeoJSON coordinates are longitude, latitude in degrees, WGS84-style geographic coordinates in the Natural Earth source (GeoJSON order `[longitude, latitude]`). Natural Earth 1:110m is suitable for overview scale rather than detailed coastline rendering.

USGS Gazetteer points use the Moon control network identified by the official Moon GIS downloads (LOLA 2011); the feed provides east longitude and planetocentric latitude. The JSON normalizes longitude from the Gazetteer's 0–360 east range to −180–180 east. Diameter is an approximate feature diameter or longest dimension, in kilometres, not a surveyed boundary. Coordinates are degrees. The NASA Apollo file uses the cited NASA NSSDC Mean Earth/Polar Axis lunar reference system with DE421; do not assume the different datasets' reference frames are identical for high precision overlay.

## Sources and provenance

- [Natural Earth, 1:110m land GeoJSON](https://github.com/nvkelso/natural-earth-vector/blob/master/geojson/ne_110m_land.geojson) and [Natural Earth public domain terms](https://www.naturalearthdata.com/about/terms-of-use/). Natural Earth describes itself as public domain; source layer is `ne_110m_land`.
- [USGS Gazetteer GIS downloads](https://planetarynames.wr.usgs.gov/GIS_Downloads) lists the Moon control network as LOLA 2011 and provides nightly KML/KMZ downloads; the page specifies east longitude and planetocentric latitude for those GIS files.
- [USGS Gazetteer specifics](https://planetarynames.wr.usgs.gov/Page/Specifics) defines center latitude/longitude, diameter, approval status, and feature-type fields. [USGS Gazetteer](https://planetarynames.wr.usgs.gov/) is maintained by USGS Astrogeology in cooperation with the IAU Working Group for Planetary System Nomenclature.
- [NASA NSSDC Apollo landing site coordinates](https://nssdc.gsfc.nasa.gov/planetary/lunar/lunar_sites.html) specifies the planetocentric Mean Earth/Polar Axis system and DE421, and lists Lunar Module coordinates for Apollo 11, 12, 14, 15, 16, and 17. The page states positions were determined from LRO images (Wagner et al., *Icarus* 283, 92–103, 2017).

## Validation

The refresh script checks that all 15 selected Moon features are present and that each latitude, normalized longitude, and positive diameter is in range. It downloads and JSON-parses Earth GeoJSON and reports the resulting feature counts. Data snapshots are committed so examples do not need network access at runtime.
