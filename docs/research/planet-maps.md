# Planet atlas map textures

The atlas maps in [`viz/examples/atlas/maps/`](../../viz/examples/atlas/maps/) are unmodified NASA JPEG downloads. Both are equirectangular (plate carrée) global maps with a 2:1 aspect ratio and north at the top. They can be sampled directly as color/albedo textures on a sphere.

## Files and provenance

| File | Native size | Source / credit |
| --- | ---: | --- |
| `earth.jpg` | 5400 × 2700 | [NASA Blue Marble: Next Generation with Topography and Bathymetry](https://science.nasa.gov/earth/earth-observatory/blue-marble-next-generation/base-topography-bathymetry/), January 2004. NASA Goddard Space Flight Center; Blue Marble data courtesy of Reto Stockli (NASA/GSFC). MODIS/Terra 2004 base imagery with land relief and ocean bathymetry. |
| `moon.jpg` | 2048 × 1024 | [NASA SVS CGI Moon Kit](https://svs.gsfc.nasa.gov/4720/), `lroc_color_2k.jpg`. Color and elevation maps assembled from Lunar Reconnaissance Orbiter Camera and Lunar Orbiter Laser Altimeter team data; visualization by Ernie Wright (USRA), scientist Noah Petro (NASA/GSFC). |

Earth's NASA resource page offers 5400 × 2700 global JPEG and GeoTIFF options. The bundled January JPEG is the unaltered 5400 × 2700 global original and is about 2.5 MB. The Moon kit's compact original JPEG is 2048 × 1024 (about 448 KB); higher resolution source TIFFs are available from NASA, but are much larger. NASA describes the color product as optimized for aesthetics rather than scientific measurements.

### Projection and shader mapping

Both source maps are global longitude/latitude rasters. The horizontal axis traverses 360° longitude, with 0° longitude at the image center; the vertical axis runs from north at the top to south at the bottom. The maps are not cylindrical Mercator projections. Keep the original pixels and map the complete image to a sphere. For a sphere UV convention with `u=0` at the texture's left edge and `v=0` at its bottom, use `u = fract(longitudeEast / 360 + 0.5)` and `v = 0.5 - latitude / 180`; flip `v` if the image loader treats its first row as the bottom. Longitude sign may need reversing if the sphere's positive rotation axis or camera convention differs. Check the prime meridian (central vertical seam midpoint) and recognizable features before fixing the sign.

The NASA CGI Moon Kit says its maps are centered on 0° longitude. Use the same centered longitude mapping; apply the atlas's chosen lunar prime-meridian/rotation convention consistently when orienting the Moon in the scene. The texture is a color/albedo map, not a height map.

## Refresh and integrity

Run [`refresh-assets.sh`](../../viz/examples/atlas/maps/refresh-assets.sh) from any directory to download the original files from their direct NASA URLs and print their SHA-256 digests. The checked-in downloads currently have these SHA-256 values:

```text
earth.jpg  1684c4f8f51970dcb4a7451302bf3be17bed657aed9fece6f80d7b191e8afa3d
moon.jpg   f7130a1822681fa7512d7dcfd40db8c10b9ba4f06777910348698260ed7a2170
```

The script intentionally reports hashes rather than enforcing them, so a changed NASA source can be reviewed and documented before updating the expected values.
