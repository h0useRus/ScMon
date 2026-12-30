# Vehicle images (originals)

`hullprint/`: top, side and front views (512x512) of ships and ground vehicles from
[Hullprint](https://github.com/voidput/hullprint) by SC ORG LABS, with the developer's permission, as of
its commit 0f8d13b; `ships.json` is its list of their names, roles, sizes, crews and dimensions. The PNG is from sccraftlab.com (1280x720,
nose left), for the vehicle Hullprint has none of, and `image_urls.json` that site's list of names.
`more.tsv` has the facts of vehicles Hullprint does not have yet, from the game's data: shown without images.
`prep.py` turns them into the images ScMon embeds and serves (crates/scmon/assets/ships):

    python assets/vehicles/prep.py

Star Citizen imagery of Cloud Imperium Games, used under the CIG fan content terms (fan kit);
not covered by this repository's licence.
