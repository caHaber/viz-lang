# Keplerian orbit helper

`viz_runtime::orbit` provides a pure Rust, serde-ready educational orbit model. `OrbitElements` stores a semi-major axis in km, eccentricity, orientation angles in degrees, period in days, and mean anomaly/epoch. Construct with `Orbit::new(elements)` to validate the elements, or use `Orbit::moon()` for the built-in mean Earth/Moon ellipse. `sample(day)` evaluates an absolute day relative to `epoch_day` and returns Earth-centered position in km, velocity in km/day, distance, speed, mean-anomaly phase, and true anomaly. Vector JSON is an array `[x,y,z]`. `sample_path(count)` returns evenly spaced positions for one closed orbit, including both endpoints.

The axes are right handed, with +Z north. Orientation applies argument of periapsis, inclination about the ascending-node line, then ascending node about +Z. `camera_orbit_position(radius, azimuth_deg, elevation_deg)` uses azimuth from +X toward +Y and elevation above XY. Barycentric locations use the conventional Earth/Moon mass ratio 81.3005690769.

The default uses a = 384,400 km, e = 0.0549, i = 5.145°, and sidereal period = 27.32166 days. These rounded mean values describe a fixed Kepler ellipse. The real lunar orbit's elements change over time and are affected by the Sun and other bodies; the helper omits perturbations, precession, libration, and apparent/observer coordinates. It also treats the orbital plane's orientation as fixed. Tidal locking can be visualized by rotating the Moon once per orbit, but this module does not model surface attitude.

Sources: [NASA Moon Fact Sheet](https://nssdc.gsfc.nasa.gov/planetary/factsheet/moonfact.html) lists semi-major axis, eccentricity, inclination, and revolution period; [NASA GSFC Eclipses and the Moon's Orbit](https://eclipse.gsfc.nasa.gov/SEhelp/moonorbit.html) gives 27.32166 days and mean perigee/apogee values. The distance and eccentricity imply approximate ellipse limits of 363,296 km and 405,504 km; these are model values from the rounded elements, not a live ephemeris.

## Open the same instant in Atlas and Studio

Open `/atlas?t=0.5#orbit` for lunar apogee or `/atlas?t=0.375#launch` for a later point in the illustrated flight. Atlas accepts one numeric `t` between 0 and 1, inclusive, and opens paused. The fraction is relative to elapsed model time. For the Moon, 0 is perigee and 1 is the end of the model period. For launch, 0 is lift-off and 1 is 101.4 minutes. Orbit entry occurs at 9 minutes.

The links under the profile send the current fraction to the corresponding Studio altitude, lunar distance, or lunar path chart. Atlas evaluates the model at that fraction. The matching Studio time-linked charts use 513 samples including the endpoints, so their nearest plotted row can differ from the exact selected instant by up to half a sampling interval. The altitude link uses the full illustrated flight profile, including the 92.4-minute orbit after the ascent.

Only the numeric time and public chart identifier travel in these links. The controls work from the hosted routes, the project’s static subpath, and adjacent standalone Atlas and Studio HTML files.
