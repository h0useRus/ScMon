# Ship top views

The hologram top views of the ships and ground vehicles shown on the MFD's SHIP page, one image
per base model (variants share it, see `names.tsv`), embedded in ScCoPilot by build.rs. Made from
the originals in assets/vehicles by its `prep.py`; do not edit them by hand.

Each image is the source's alpha alone (the holograms are a single colour), cropped to the ship,
turned nose up, at most 512 px, in 32 levels: ScCoPilot tints it. `names.tsv` maps the source
site's display names to the images, for ships whose class name does not lead to one.

Star Citizen imagery of Cloud Imperium Games, from sccraftlab.com, used under the CIG fan content
terms (fan kit); not covered by this repository's licence.
