# Ship views

The hologram views of the ships and ground vehicles shown on the MFD's STATUS and SHIP pages: from the
top here, from the side and the front in `side/` and `front/`. Embedded in
ScMon, which serves them to the displays (`/vehicle/model`), by build.rs. Made from the originals in assets/vehicles by its `prep.py`; do not edit them by
hand.

Each image is one brightness (the displays tint it), cropped to the ship, at most 512 px.
`names.tsv` maps display names to the images, for vehicles whose class name does not lead to one;
`info.tsv` has the role, size, crew and dimensions (empty where the source's contradict the ship's shape).

From [Hullprint](https://github.com/voidput/hullprint) by SC ORG LABS, with the developer's permission
(the Drake Pitbull from sccraftlab.com). Star Citizen imagery of Cloud Imperium Games, used under the
CIG fan content terms (fan kit); not covered by this repository's licence.
