# Changelog

## 0.6.0 (Released)

Rovar now uses Solor on desktop, Web, and Android. The previous GPUI editor is no longer maintained.

### Added

- Edit designs and prototypes on Android tablets with the full editor. Pan and zoom with two fingers, select multiple layers, and long-press the canvas for editing commands.
- Browse projects and play prototypes on Android phones. Swipe between frames, pinch to inspect details, and long-press files to rename or move them.
- Organize projects in nested folders that open directly from the file grid. Sort files and folders by name, creation date, or last edit.
- Search by project or frame name and start a presentation from any visible frame with **Play from frame**.
- When a desktop AI agent asks to end a presentation, Rovar shows the agent's name. You can accept or decline. If you don't respond within 60 seconds, Rovar returns to the editor.

### Improved

- Restore tabs on startup and load each document when you select its tab.
- Reuse rendered SVG regions and text layouts to keep the canvas responsive during continuous zoom.
- Use browser fonts for text in the Web editor and project previews.
- Build both the standalone and server editions of the Web editor with the Solor CLI. Trunk is no longer required.

### Fixed

- Zoom the Web canvas with a pinch or Ctrl+scroll without changing the browser's zoom level.
- Show preview images for imported videos in the Web editor and in frame thumbnails.

## 0.5.1

### Added

- Add strokes and effects to multiple shapes or nested groups, including paths converted from SVG. Each layer keeps its existing styles.
- Adjust stroke width across the selection by typing a value or dragging the weight label. Undo the entire adjustment in one step.
- Build Rovar or open a development shell with Nix flakes on x86_64 Linux, ARM64 Linux, and Apple silicon Macs.

## 0.5.0

### Added

- Run multiple prototype actions from a single click or hover.
- Build nested scrollable areas in prototypes with fixed layers, draggable scrollbars, and scroll-to actions.
- Animate transitions with directional wipes, blur, slides, zooms, flips, and other effects. Set a custom duration and easing curve.
- Highlight selected text with a background color.

### Improved

- Redesigned the Prototype panel for editing actions, transitions, and scrolling. Connection lines focus on the selection and simplify when zoomed out.
- Reduced delays when opening or restarting a presentation, moving the pointer, or switching between prototype states.
- Made large canvases more responsive and reduced idle memory use after closing documents.
- Expanded the AI design interface to support the new prototype controls and paginate document reads.
- Added rotating diagnostic logs and cleaned up stale editor session records at startup.

### Fixed

- Keep prototype popups and overlays from passing clicks to layers underneath.
- Load media for the presented frame and open overlay, including images as they scroll into view.
- Render all gradient stops across the affected text range in the editor and exports.
- Keep frame titles and selection handles beneath sidebars and tabs.

## 0.4.0

### Added

- Layered fills and strokes with independent paint, opacity, visibility, and ordering controls.
- Bold, italic, underline, and strikethrough text formatting.
- Expanded AI design controls for tabs, pages, components, variants, masks, Boolean operations, path editing, text ranges, layouts, effects, and shared color styles, including background document editing and undo/redo.
- Install the bundled `rovar-design` skill from Settings and check that it matches the running application.
- A dedicated settings page with startup update notifications and manual release checks.

### Improved

- Softer editor sidebars with clearer groups and spacing.
- Redesigned color style picker with inline saving, and gradient panels that grow with available space while keeping their position stable.
- Discover running editor instances and their executable paths through a shared location.
- Use the system certificate store for HTTPS connections.

### Fixed

- Release image atlas resources when their last owner is dropped.
- Keep paint layer selection and gradient stops consistent when rearranging layers or using undo/redo.
- Keep paint opacity controls and image fill previews in sync, and prevent input blur from reselecting another layer.
- Match document preview and project thumbnail backgrounds to the active theme.

## 0.3.0

AI agents can now create and refine editable designs in the running desktop editor, with a local protocol and the `rovar-design` skill.

### Added

- AI-assisted design on Windows, macOS, and Linux: inspect the current document and selection, create and update layers, refine layouts, and review rendered previews. Changes use the editor's undo history and normal save/sync flow.
- The `rovar-design` skill and `just install-skill` installer, with discovery of installed desktop applications.
- Local CLI session discovery, live capability and schema queries, revision-checked atomic edits, and retry handling that prevents duplicate edits.
- Agent-driven image, SVG, audio, and video imports, asset source replacement that preserves existing layers, and prototype interaction configuration.
- SVG import with the choice to preserve the vector asset or convert supported artwork into editable paths and groups.
- Audio import and playback, embedded cover artwork, and a shared media menu for image, audio, and video imports.
- Prototype dissolve transitions with configurable durations for frame navigation and component variant switching.
- Prototype overlays with placement, backdrop, and outside-click dismissal controls.
- Prototype audio/video actions for playback, seeking, volume, and muting, plus video playback speed.
- Prototype property actions to change an element's appearance, geometry, text, or layout during playback, without modifying the source document.
- Canvas context-menu creation and file imports at the clicked position, plus a control to collapse all layers.

### Improved

- Reduce repeated scene and hierarchy scans, cache group bounds, and skip off-screen artwork to improve editing and rendering of large canvases.
- Simplify desktop and Web/server build commands and include shader compiler support in Windows MSVC builds.

### Fixed

- Match editing shortcut bindings and labels to the runtime platform, including the Web editor.
- Preserve keyboard focus when scrubbing gradients or clicking inspector and font controls.
- Fix first-time macOS app packaging when the destination application bundle does not exist.

## 0.2.0

### Added

- Responsive layout constraints, wrapping, minimum/maximum sizes, frame presets, and editable grid layouts.
- Component sets with named variants and instance switching that preserves matching overrides.
- Non-destructive Boolean operations and editable, nested vector masks.
- Stacked drop shadows, inner shadows, layer blur, background blur, and contour glow with PNG/SVG export.
- Layer blend modes, group opacity, and editable four-point gradient fills.
- Prototype connections with click/hover navigation, component variant switching, and configurable hover exit behavior.
- System, light, and dark themes, plus animated inspector disclosures.

### Improved

- Simplified the presentation toolbar and automatically fit frames to the available viewport.
- Preserve layout constraints when moving objects or scrubbing properties.
- Correct background blur compositing and recover node identities in legacy component snapshots.
- Restore temporary hover navigation correctly and end hover interactions when the playback window is resized.

## 0.1.0

Initial release.

- Desktop editor for Linux, macOS, and Windows, with an experimental Web editor and persistent browser workspaces.
- Multi-page documents, artboards, vector shapes, Bézier editing, text, images, video, and non-destructive image cropping.
- Auto layout, reusable components and linked instances, color styles, and editable multi-stop gradients.
- Canvas measurements, snapping, multi-selection resizing, repeated duplication, corner editing, and trackpad zoom.
- Local files and self-hosted personal/team workspaces, incremental synchronization, account management, and conflict resolution.
- PNG/SVG export with per-object settings, document thumbnails, and English/Simplified Chinese interfaces.
- Cross-platform packaging, automated checks, and release drafts generated from version tags.
