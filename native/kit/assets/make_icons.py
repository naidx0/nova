"""Writes the few stand-in icons the screens need that the icon lane has not drawn yet.

The icon set is the lane's (repo `assets/icons`, branch redesign/icons). These four are listed under "Not drawn
yet" in docs/redesign/ICONS.md; paths are Lucide's (ISC licence), copied from app/ui/src/icons.ts where the app
already uses them. Delete each one when the lane ships it; nova_kit::icons::path is the single lookup.
Run: python -I native/kit/assets/make_icons.py
"""
from pathlib import Path

HERE = Path(__file__).resolve().parent / "icons"
SW = 1.25
ICONS = {
    "monitor": '<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>',
    "laptop": '<rect width="18" height="12" x="3" y="4" rx="2" ry="2"/><path d="M2 20h20"/>',
    "sun": '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M6.3 17.7l-1.4 1.4M19.1 4.9l-1.4 1.4"/>',
    "moon": '<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/>',
    # Chat lane stand-ins (Nov 5): glyphs 102-114 draw that the icon lane has not shipped (return key, video, providers).
    "corner-down-left": '<path d="m9 10-5 5 5 5"/><path d="M20 4v7a4 4 0 0 1-4 4H4"/>',
    "video": '<path d="m16 13 5.2 3.5a.5.5 0 0 0 .8-.4V7.9a.5.5 0 0 0-.8-.4L16 11"/><rect x="2" y="6" width="14" height="12" rx="2"/>',
    "provider-anthropic": '<path d="M12 3v18M3 12h18M5.6 5.6l12.8 12.8M18.4 5.6 5.6 18.4"/>',
    "provider-openai": '<path d="M12 3.5 19.4 7.75v8.5L12 20.5l-7.4-4.25v-8.5z"/><circle cx="12" cy="12" r="3"/>',
    "provider-xai": '<circle cx="12" cy="12" r="7.5"/><path d="M5 19 19 5"/>',
    "provider-google": '<path d="M12 3c.6 4.5 4.5 8.4 9 9-4.5.6-8.4 4.5-9 9-.6-4.5-4.5-8.4-9-9 4.5-.6 8.4-4.5 9-9z"/>',
}
for name, body in ICONS.items():
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" '
           f'stroke="black" stroke-width="{SW}" stroke-linecap="round" stroke-linejoin="round">{body}</svg>\n')
    (HERE / f"{name}.svg").write_bytes(svg.encode())
print(len(ICONS), "icons")
