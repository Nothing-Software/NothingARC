# Nothing Software Design Language for ARC

NTorrent's Qt theme source separates the window palette, monochrome icons, and semantic colors for state. ARC uses those conventions with Rune's existing shell and components. The palette below is the ARC specification.

| Role | Value |
| --- | --- |
| Main canvas | `#121212` |
| Sidebar | `#0F0F0F` |
| Raised surface and input | `#202020` |
| Separator | `#2A2A2A` |
| Primary text | `#E8E8E8` |
| Secondary text | `#A8A8A8` |
| Disabled text | `#747474` |
| Hover fill | `#262626` |
| Pressed fill | `#303030` |
| Selected fill and indicator | `#353535` and `#D0D0D0` |
| Keyboard focus outline | `#A8C2FF` |
| Success, warning, error | `#81C99A`, `#E0BA72`, `#EF9090` |

Use a 4-point spacing grid with 8- and 12-point padding where the content needs it. Shared controls use 4-point radii, while fields and dialogs use 6. Chrome icons are normally 16 points and monochrome. Preserve platform text rendering and the available font preferences. Keep conversation text at 14 points with 21–22.4 point line height, and retain monospace text for code, diffs, and the terminal. Use flat, opaque surfaces with one-point dividers where regions meet. Keyboard focus, current selection, and important states must remain recognizable by shape or position as well as color.

## UI map

Paths are relative to [packages/desktop](../packages/desktop).

| Surface | Existing owner | Styling scope |
| --- | --- | --- |
| Window chrome, toolbar, tabs | `apps/desktop/src/shell/view/titlebar`, `shell/view/tab_strip`, `crates/opencode-ui/src/tab.rs` | Align controls, tab selection, and dividers. Preserve window drag and native controls. |
| Projects and sessions | `apps/desktop/src/shell/view/sidebar`, `features/projects` | Compact rows, hierarchy, selected session, and project navigation. |
| Chat, tools, permissions and composer | `crates/session-view/src/{composer,tools,dock}`, `apps/desktop/src/shell/view/composer` | Preserve transcript readability, permission choices, tool output, and input focus. |
| Model, agent and effort pickers | `crates/opencode-pickers` | Use shared menus and keyboard focus styling. |
| Diff and terminal | `crates/opencode-code-view`, `features/terminal-surface` | Style surrounding chrome and keep syntax, diff, and ANSI meanings. |
| Menus, tooltips, dialogs and status feedback | `crates/opencode-ui/src/{popup,popover,dialog,tooltip,toast}`, `apps/desktop/src/shell/chrome` | Use consistent surfaces, focus outlines, and feedback colors. Preserve menu and overlay routing. |
| Settings | `features/settings`, `apps/desktop/src/dialogs/settings` | Apply the same control and spacing tokens to settings navigation and forms. |

## Patch sequence

1. Establish the baseline with the upstream Windows build and capture the starting screens using fixture data.
2. Keep semantic colors in the existing `opencode-ui` palette and theme system. Keep sizing and type in the shared style layer. Use the existing widgets to apply these roles consistently.
3. Patch shell chrome first, then chat and its controls, then auxiliary surfaces. Keep each patch small enough to cherry-pick independently and avoid changes to storage, APIs, and interaction state machines.
4. Compare the same live windows at the same size and scale before and after each patch. Cover Home, a populated chat, model picker, diff, terminal, settings, and permissions. Exercise hover, pressed, selected, focused, and disabled states. Use fixture or scratch data for screenshots that will be shared.
