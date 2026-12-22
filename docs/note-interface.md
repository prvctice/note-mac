# NOTE interface system

Treat NOTE as one instrument with consistent controls across surfaces.

- Shared foundations live in [`instrument-menus.css`](../styles/instrument-menus.css): neutral surface, field and border tokens; muted labels; pale blue selection; 8px control corners and 16px menu corners.
- Shared SVG icons and dismiss buttons live in [`design-system.ts`](../src/ui/design-system.ts). Use the same 24px viewBox, 1.7px rounded stroke and 36px circular close target. Icon-only controls need accessible names and visible keyboard focus.
- Close returns to playing. Settings apply immediately.
- Panels share the same materials, control states and spacing rhythm. The [design system](../DESIGN_SYSTEM.md) holds the details.
- Reserve strong color for state, not arbitrary categories. Keep action labels concrete, help secondary, and related controls adjacent.
- Validate both scroll endpoints, keyboard dismissal, and narrow layouts when changing menu chrome.
