# Earth underlay

**Image credit: NASA Earth Observatory.** Reto Stöckli, NASA Goddard Space
Flight Center, *Blue Marble: Next Generation*, July 2004, with topography and
bathymetry. `blue_marble.blood` holds the original [5400 × 2700 NASA JPEG](https://assets.science.nasa.gov/content/dam/science/esd/eo/images/bmng/bmng-topography-bathymetry/july/world.topo.bathy.200407.3x5400x2700.jpg)
(2,308,798 bytes; SHA-256 `4f4240673a3a1b173d61b92ca4b07bac5fd17059ea5f725ba6da5a9c5386b7ba`).

NASA's [dataset credits](https://science.nasa.gov/earth/earth-observatory/blue-marble-next-generation/#hds-sidebar-nav-5)
specifically address republication: “Anyone using or republishing Blue Marble:
Next Generation please credit ‘NASA Earth Observatory.’” The [NASA media
guidelines](https://www.nasa.gov/nasa-brand-center/images-and-media/) cover
texture maps and computer graphical simulations and permit factual use without
endorsement. Keep the credit when redistributing imagery or publishing renders.
No endorsement is implied.

## Framing

Target the globe center. For the Sahara, try yaw `0.262` and pitch `0.419`
(15° E, 24° N). At distance `3.2 × radius` the whole globe fits. At `1.2 × radius`
the same camera shows a regional view. Keep the eye outside the sphere.
Set `data.land` to `false` for a plain shaded surface.

The map is a static monthly MODIS composite with shaded relief. Lighting follows
the camera. At the equator each texel spans about 7.4 km; closer zooms magnify
the same imagery. No network access is required. The first visible globe loads
the map and builds linear-light mipmaps on the GPU. Views on one device with
the same HDR format share one texture (about 74 MiB with all levels) and keep
separate camera uniforms. GPUs with smaller texture limits decode a reduced
resolution directly from the JPEG.
