import QtQml
import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Lays a view of the shell out at each size of a screen, one after the other as when
// the display changes, and reports the text that its frame does not hold. It ends with
// the number of faults.
// Its window never opens: items are laid out only in one.
Window {
    id: root

    required property ShellController shell
    // The component, the one in it that tells the scene from the others, and the
    // name of the scene, for the report.
    required property string view
    required property string shows
    required property string scene
    // The sizes of the screens, as "1280x800".
    required property list<string> sizes
    // Names the interface does not choose, which alone may be elided.
    required property list<string> names

    property list<string> faults
    // The view, and the place of its size in `sizes`.
    property Item checked
    property int at: 0

    // Those drawn over a game, in windows of their own.
    readonly property list<string> overlays: ["QuickAccess", "NoController", "ProgramKeyboard", "NoticeLayer"]
    // WCAG 2, level AA.
    readonly property real leastOfText: 4.5
    readonly property real leastOfMarks: 3

    function sizeAt(place) {
        const [pixels, millimetres] = sizes[place].split("@");
        const [width, height] = pixels.split("x").map(Number);
        return {
            width: width,
            height: height,
            panelHeight: Number(millimetres?.split("x")[1] ?? 0)
        };
    }

    // The items under `item`; of a list, only the rows that it has placed. It makes others
    // ahead of time, not drawn and maybe half made.
    function under(item) {
        const list = item.parent;
        if (!(list instanceof ListView || list instanceof GridView) || item !== list.contentItem)
            return Array.from(item.children);
        return Array.from({
            length: list.count
        }, (_, index) => list.itemAtIndex(index)).filter(made => made !== null);
    }

    // Positioners, layouts and lists place their items before a frame is drawn, and
    // none is here.
    function lay(item) {
        if (!item.visible)
            return;
        for (const child of under(item))
            lay(child);
        if (typeof item.forceLayout === "function")
            item.forceLayout();
        item.ensurePolished();
    }

    function settle(view) {
        for (let pass = 0; pass < 3; ++pass)
            lay(view);
    }

    function box(item, x, y, width, height) {
        const area = item.mapToItem(root.contentItem, x, y, width, height);
        return {
            left: area.x,
            top: area.y,
            right: area.x + area.width,
            bottom: area.y + area.height
        };
    }

    // Where the lines of a text are, each as high as its type style says.
    function lines(text) {
        const width = text.contentWidth;
        const height = text.lineHeightMode === Text.FixedHeight ? text.lineCount * text.lineHeight : text.contentHeight;
        const x = text.effectiveHorizontalAlignment === Text.AlignRight ? text.width - width : text.effectiveHorizontalAlignment === Text.AlignHCenter ? (text.width - width) / 2 : 0;
        const y = text.verticalAlignment === Text.AlignVCenter ? (text.height - height) / 2 : text.verticalAlignment === Text.AlignBottom ? text.height - height : 0;
        return box(text, x, y, width, height);
    }

    // Half a pixel is lost to rounding.
    function holds(outer, inner) {
        return inner.left >= outer.left - 0.5 && inner.right <= outer.right + 0.5 && inner.top >= outer.top - 0.5 && inner.bottom <= outer.bottom + 0.5;
    }

    function meet(a, b) {
        return a.left < b.right - 0.5 && b.left < a.right - 0.5 && a.top < b.bottom - 0.5 && b.top < a.bottom - 0.5;
    }

    function common(a, b) {
        return {
            left: Math.max(a.left, b.left),
            right: Math.min(a.right, b.right),
            top: Math.max(a.top, b.top),
            bottom: Math.min(a.bottom, b.bottom)
        };
    }

    // What a list leaves of a text: the rest is under its edge.
    function seen(text) {
        return text.clip.scrolls ? {
            left: text.at.left,
            right: text.at.right,
            top: Math.max(text.at.top, text.clip.top),
            bottom: Math.min(text.at.bottom, text.clip.bottom)
        } : text.at;
    }

    function hides(frame) {
        return frame.color.a === 1 && frame.opacity === 1;
    }

    // What a text is drawn on: the nearest frame around it that hides what is behind.
    function ground(text) {
        return text.around.find(hides);
    }

    // What is left of a frame inside its edge, which focus draws on those that
    // take it.
    function inside(frame) {
        const edge = "focused" in frame ? frame.metrics.focusFrameWidth : frame.border.width;
        return box(frame, edge, edge, frame.width - 2 * edge, frame.height - 2 * edge);
    }

    // The items of a type of the shell that show under `item`.
    function shown(item, type) {
        if (!item.visible || item.opacity === 0)
            return [];
        const found = String(item).startsWith(`${type}_`) ? [item] : [];
        return found.concat(...under(item).map(child => shown(child, type)));
    }

    function hasFocus(item) {
        return item.visible && item.opacity > 0 && (item.focused === true || under(item).some(hasFocus));
    }

    // The texts that show under `item`, each with the frames around it, the
    // nearest first, and what a list leaves of it.
    function texts(item, frames, clip) {
        const drawn = draw(item, frames, clip);
        return drawn.slice(drawn.lastIndexOf(null) + 1);
    }

    // As `texts`, in the order in which they are drawn, with null for each
    // rectangle that hides all that is drawn before.
    function draw(item, frames, clip) {
        if (!item.visible || item.opacity === 0)
            return [];
        if (clip.scrolls && item.focused === true && !holds(clip, box(item, 0, 0, item.width, item.height)))
            fault(`the focus, on ${item}, is out of sight`);
        if (item instanceof Text) {
            const at = lines(item);
            if (item.text === "" || (clip.scrolls && !meet(at, clip)))
                return [];
            return [
                {
                    item: item,
                    at: at,
                    frames: frames,
                    clip: clip
                }
            ];
        }
        let found = [];
        if (item instanceof Rectangle) {
            frames = [item, ...frames];
            if (hides(item) && holds(box(item, 0, 0, item.width, item.height), box(checked, 0, 0, checked.width, checked.height)))
                found.push(null);
        }
        if (item.clip) {
            const area = box(item, 0, 0, item.width, item.height);
            // A list scrolls what is under it.
            const scrolls = item instanceof Flickable || "scroll" in item;
            const sideways = scrolls && item.contentWidth > item.width;
            clip = {
                left: area.left,
                right: area.right,
                top: scrolls ? Math.max(clip.top, area.top) : area.top,
                bottom: scrolls ? Math.min(clip.bottom, area.bottom) : area.bottom,
                scrolls: scrolls,
                sideways: sideways
            };
        }
        for (const child of under(item))
            found = found.concat(draw(child, frames, clip));
        return found;
    }

    // Whether what an elided text loses is of a name: no word follows it.
    function cutsName(text) {
        return names.some(name => text.includes(name) && !/\p{L}/u.test(text.split(name).pop()));
    }

    // What is drawn under `item`, in order: each rectangle, picture of a theme, text and icon, with its place
    // and the opacity that is left of it. What `clip` leaves out is not drawn,
    // and a text that is dimmed as a whole is under something else.
    function painted(item, opacity, clip) {
        opacity *= item.opacity;
        if (!item.visible || opacity === 0)
            return [];
        const area = box(item, 0, 0, item.width, item.height);
        const mark = item instanceof Icon || item instanceof ButtonGlyph;
        if (mark || item instanceof Text) {
            const at = mark ? area : lines(item);
            return meet(at, clip) && opacity === 1 ? [
                {
                    ink: item,
                    least: mark ? leastOfMarks : leastOfText,
                    at: common(at, clip)
                }
            ] : [];
        }
        const found = item instanceof Rectangle ? [
            {
                colorUnder: ink => colorUnder(item, area, ink, opacity),
                hides: !item.gradient && item.color.a * opacity === 1,
                at: common(area, clip)
            }
        ] : item instanceof Backdrop && item.source.toString() !== "" ? [
            {
                picture: true,
                at: common(area, clip)
            }
        ] : [];
        if (item.clip)
            clip = common(area, clip);
        return found.concat(...under(item).map(child => painted(child, opacity, clip)));
    }

    // What a rectangle is at the middle of `ink`, along its gradient if it has one.
    function colorUnder(item, area, ink, opacity) {
        let color = item.color;
        if (item.gradient) {
            const along = item.gradient.orientation === Gradient.Horizontal ? (ink.left + ink.right) / 2 - area.left : (ink.top + ink.bottom) / 2 - area.top;
            const place = along / (item.gradient.orientation === Gradient.Horizontal ? area.right - area.left : area.bottom - area.top);
            const stops = Array.from(item.gradient.stops);
            const next = Math.max(1, stops.findIndex(stop => stop.position >= place));
            const [from, to] = [stops[next - 1], stops[next]];
            const share = Math.max(0, Math.min(1, (place - from.position) / (to.position - from.position)));
            const [a, b] = [Qt.color(from.color), Qt.color(to.color)];
            const mix = part => a[part] + (b[part] - a[part]) * share;
            color = Qt.rgba(mix("r"), mix("g"), mix("b"), mix("a"));
        }
        return Qt.rgba(color.r, color.g, color.b, color.a * opacity);
    }

    function luminance(color) {
        const [red, green, blue] = [color.r, color.g, color.b].map(part => part <= 0.04045 ? part / 12.92 : Math.pow((part + 0.055) / 1.055, 2.4));
        return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    }

    // Every text and icon is read on what is under it, in the palette in use. One that is
    // greyed is not: the interface says why beside it.
    function checkContrast(view) {
        // Over a game, as dark or as light as it may be.
        const grounds = overlays.includes(root.view) ? [Tokens.screenBlack, Tokens.lightPalette.bgElevated] : [Tokens.bgBase];
        const layers = painted(view, 1, box(view, 0, 0, view.width, view.height));
        layers.forEach((layer, i) => {
            if (!layer.ink || layer.ink.text === "" || layer.ink.color === Tokens.textDisabled)
                return;
            const below = layers.slice(0, i).filter(under => !under.ink && holds(under.at, layer.at));
            // `tests/themes.rs` measures that one on each picture.
            const picture = below.map(under => under.picture === true).lastIndexOf(true);
            if (picture >= 0 && !below.slice(picture).some(under => under.hides) && layer.ink.color !== Tokens.textPrimary)
                fault(`“${layer.ink.text ?? layer.ink.name}” is not in textPrimary over the picture of a theme`);
            const contrasts = grounds.map(ground => {
                for (const under of below)
                    if (!under.picture)
                        ground = Qt.tint(ground, under.colorUnder(layer.at));
                const [low, high] = [luminance(ground), luminance(layer.ink.color)].sort((a, b) => a - b);
                return (high + 0.05) / (low + 0.05);
            });
            const least = Math.min(...contrasts);
            if (least < layer.least)
                fault(`“${layer.ink.text ?? layer.ink.name}” has a contrast of ${least.toFixed(1)} in the ${Tokens.light ? "light" : "dark"} palette`);
        });
    }

    function fault(what) {
        faults.push(`${scene}, ${checked.width}x${checked.height}, x${shell.uiScale.toFixed(2)}: ${what}`);
    }

    function check(view) {
        const report = (text, what) => fault(`“${text.item.text}” ${what}`);
        const named = shown(view, shows);
        if (named.length === 0)
            fault(`${shows} does not show`);
        if (named.some(item => item.showsFocus === true && !hasFocus(item)))
            fault(`${shows} shows no focus`);
        for (const dialog of named.filter(item => item instanceof DialogLayer)) {
            const above = box(view, 0, 0, view.width, dialog.metrics.contentBottom);
            if (shown(dialog, "DialogCard").some(card => !holds(above, box(card, 0, 0, card.width, card.height))))
                fault(`${shows} runs over the hints`);
        }
        if (root.view === "HomeScreen" && (shell.screen === Shell.QuickAccess || shell.systemLayerOpen) && hasFocus(view))
            fault("the focus shows under a layer");
        const whole = {
            left: 0,
            top: 0,
            right: view.width,
            bottom: view.height
        };
        const all = texts(view, [], whole);
        if (all.length === 0)
            fault("no text shows");
        for (const tile of shown(view, "GameTile")) {
            if (tile.showsTitle && !tile.covered && !texts(tile, [], whole).some(text => text.item.text === tile.name))
                fault(`the tile of “${tile.name}” has neither its cover nor its title`);
        }
        for (const recent of shown(view, "RecentView")) {
            const titles = texts(recent, [], whole).map(text => text.item.text);
            for (const tile of shown(recent, "GameTile"))
                if (titles.filter(title => title === tile.name).length > 1)
                    fault(`the title “${tile.name}” shows twice`);
        }
        for (const text of all) {
            // A text beside a frame, as the label under a round button, is not in it.
            text.around = text.frames.filter(frame => frame !== view && meet(box(frame, 0, 0, frame.width, frame.height), text.at));
            if (text.item.truncated && !cutsName(text.item.text))
                report(text, "is cut short");
            // Qt may let a text that it cuts run over by less than a pixel.
            if (text.item.contentWidth > text.item.width + (text.item.truncated ? 1 : 0.5))
                report(text, "is wider than its place");
            const clipped = text.clip.sideways ? {
                left: text.at.left,
                right: text.at.right,
                top: text.clip.top,
                bottom: text.clip.bottom
            } : text.clip.scrolls ? {
                left: text.clip.left,
                right: text.clip.right,
                top: text.at.top,
                bottom: text.at.bottom
            } : text.clip;
            // The rows and the grid of tiles run past the edge of the screen.
            if (!text.frames.some(frame => frame instanceof GameTile || frame instanceof LibraryTile) && !holds(clipped, text.at))
                report(text, "is clipped, or off the screen");
            if (text.around.some(frame => !holds(inside(frame), text.at)))
                report(text, "overflows its frame");
        }
        // A list hides what is past its edges.
        const drawn = text => text.clip.scrolls ? {
                left: text.at.left,
                right: text.at.right,
                top: Math.max(text.at.top, text.clip.top),
                bottom: Math.min(text.at.bottom, text.clip.bottom)
            } : text.at;
        all.forEach((text, i) => {
            for (const other of all.slice(i + 1)) {
                if (ground(other) === ground(text) && meet(seen(text), seen(other)))
                    report(text, `runs over “${other.item.text}”`);
            }
        });
        // A size that depends on itself would change for ever.
        lay(view);
        for (const text of all) {
            const at = lines(text.item);
            if (!holds(at, text.at) || !holds(text.at, at))
                report(text, "does not settle");
        }
    }

    Component.onCompleted: {
        if (!Qt.fontFamilies().includes(Tokens.fontFamily)) {
            console.error(`${Tokens.fontFamily} is not installed: see image/typeface/README.md`);
            Qt.exit(1);
            return;
        }
        // Each thing is at its place at once.
        Motion.reduced = true;
        const component = Qt.createComponent("BathynomOS.Shell", view);
        const properties = {
            shell: shell
        };
        // As once its window shows.
        if (overlays.includes(view) && view !== "NoticeLayer")
            properties.mapped = true;
        checked = component.createObject(root.contentItem, Object.assign(properties, sizeAt(0)));
        if (checked === null) {
            console.error(component.errorString());
            Qt.exit(1);
            return;
        }
        settle(checked);
        entered.start();
    }

    // Lists follow their focus at the next turn, and notices fade in.
    Timer {
        id: entered

        interval: root.view === "NoticeLayer" ? 2 * Tokens.durationBase : 0
        onTriggered: {
            // Covers load on another thread: wait for them.
            if (root.shown(root.checked, "GameTile").some(tile => tile.loading))
                return restart();
            root.settle(root.checked);
            root.check(root.checked);
            // The colours do not depend on the size.
            if (root.at === 0)
                for (const light of [true, false]) {
                    Tokens.light = light;
                    root.checkContrast(root.checked);
                }
            if (++root.at < root.sizes.length) {
                Object.assign(root.checked, root.sizeAt(root.at));
                root.settle(root.checked);
                return restart();
            }
            for (const fault of root.faults)
                console.error(fault);
            Qt.exit(root.faults.length);
        }
    }
}
