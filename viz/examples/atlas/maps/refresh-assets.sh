#!/bin/sh
set -eu

# Refresh the bundled, unmodified NASA source maps from their original hosts.
cd "$(dirname "$0")"
curl --fail --location --silent --show-error \
  'https://assets.science.nasa.gov/content/dam/science/esd/eo/images/bmng/bmng-topography-bathymetry/january/world.topo.bathy.200401.3x5400x2700.jpg' \
  --output earth.jpg
curl --fail --location --silent --show-error \
  'https://svs.gsfc.nasa.gov/vis/a000000/a004700/a004720/lroc_color_2k.jpg' \
  --output moon.jpg

shasum -a 256 earth.jpg moon.jpg
