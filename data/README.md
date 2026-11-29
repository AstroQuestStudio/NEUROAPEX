# data/

`real_circuits.json` : centre lines of real circuits, a **derived database** of OpenStreetMap data.

- Source: © OpenStreetMap contributors, <https://www.openstreetmap.org/copyright>.
- Licence of this file: [Open Database Licence (ODbL) 1.0](https://opendatacommons.org/licenses/odbl/1-0/). It is the
  one part of this repository that is not under the MIT licence of the code. If you redistribute it, keep this credit.
- Content: for each circuit, the loop assembled from OpenStreetMap ways (`osm_ways` lists their ids, so every point can
  be traced back), resampled every 30 m, in metres around the loop's bounding box centre, with the official length, the
  length of the reconstructed loop, and the list of repairs where the data had a gap.
- Elevation: each point also carries `lat_lon` (latitude and longitude, reconstructed from the OpenStreetMap ways),
  `dem_m` (raw altitude in metres) and `elev_m` (the same, low-pass filtered along the loop, sigma 90 m, closed
  without a jump). Source of the altitudes: **Copernicus DEM GLO-90** (90 m grid; "Contains modified Copernicus
  data", © European Union, Copernicus programme), served by the public **Open-Meteo Elevation API**
  (<https://open-meteo.com/en/docs/elevation-api>, data under CC BY 4.0). The model gives the ground, not the road:
  bridges, tunnels and embankments are not represented, and vertical accuracy is a few metres.
- Produced by `tools/import_real_circuits.py` (trace) then `tools/add_elevation.py` (altitude). Nothing in it is typed by hand.
