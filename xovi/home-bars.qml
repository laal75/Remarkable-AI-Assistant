// Recents and Favourites: two bars of notebooks on the library's home page
// (My files, at the top level), under the folders. Each bar is a row of thumbnails that
// slides sideways; tapping one opens it.
//
// Loaded by home-bars.qmd from /home/root/ghostwriter/home-bars.qml, so the bars can be
// changed without restarting the notebook app: the file is read again each time the home
// page is shown. If it fails to load, only the bars are missing; the library still works.
//
// The lists come from the notebook app itself, as its document drawer gets them: the
// documents opened most recently, and the ones starred as favourites.
// Paper Pro, OS 3.29.
// SPDX-License-Identifier: GPL-3.0-only

import QtQuick

import xofm.bindings.qt
import xofm.libs.library
import xofm.libs.settings

import com.remarkable
import common
import device.view.navigator

Column {
    id: bars

    signal openDocument(string id)

    // The size of a cell in the library grid below, set by home-bars.qmd
    property real cellWidth: 270
    property real cellHeight: 400
    // The bars' thumbnails are this much smaller than the grid's, so both bars fit on the
    // page with the folders still in sight
    readonly property real shrink: 0.8
    readonly property real side: 30

    readonly property int mostRecents: 15
    // How far (device pixels) a finger must go sideways before a bar moves
    readonly property real scrollAfter: 60

    // Selecting, as in the library grid: hold a thumbnail to select it, then tap others to add
    // or take them away; the library's own action bar (move, rename, tags, delete...) acts on
    // them. The bars are made inside the library grid (ContentGridView, as gridView) and its
    // explorer view (explorerView), so they use those, and do nothing if they are not there.
    readonly property bool canSelect: typeof gridView !== "undefined" && !!gridView && gridView.canSelect
    readonly property bool selecting: typeof gridView !== "undefined" && !!gridView && gridView.isSelecting
    // Read by isSelected so the thumbnails' looks follow the selection as it changes
    readonly property int selectionSize: (typeof explorerView !== "undefined" && !!explorerView && !!explorerView.selection) ? explorerView.selection.size : 0

    function isSelected(id) {
        if (bars.selectionSize === 0) {
            return false;
        }
        try {
            return explorerView.isSelected(id);
        } catch (error) {
            return false;
        }
    }

    function toggleSelected(id) {
        if (!bars.canSelect) {
            return;
        }
        if (bars.isSelected(id)) {
            gridView.remove(id);
        } else {
            gridView.add(id);
        }
    }

    width: parent ? parent.width : 0
    topPadding: 10

    LibrarySearch {
        id: recents
        filter: LibraryView.Documents
        sortOrder: LibraryView.RecentlyOpenedDate
        library: Library
        showRecentsIfTermEmpty: false
        maximumResults: bars.mostRecents

        // It updates on a timer of its own: have the list at once for the first look
        Component.onCompleted: updateNow()
    }

    LibraryNavigator {
        id: favourites
        library: Library
        sortOrder: LibraryView.RecentlyOpenedDate
        filter: (LibraryView.Documents | LibraryView.Pinned)
        ignoreParent: true
    }

    component Bar: Column {
        id: bar

        property string title
        property var ids: []
        property string emptyText

        width: bars.width
        spacing: 6

        Text {
            x: bars.side
            text: bar.title
            font.pixelSize: 40
            font.bold: true
            color: "black"
        }

        Text {
            x: bars.side
            visible: bar.ids.length === 0
            height: visible ? implicitHeight + 24 : 0
            text: bar.emptyText
            font.pixelSize: 30
            color: "#555555"
        }

        Item {
            id: rowArea
            visible: bar.ids.length > 0
            width: parent.width
            height: visible ? bars.cellHeight * bars.shrink : 0

            ListView {
                id: row
                anchors.fill: parent
                orientation: ListView.Horizontal
                clip: true
                // It moves only as the touch area below says, in single steps: no gliding
                // (each frame of a glide is a redraw on the e-paper screen)
                interactive: false
                leftMargin: bars.side - 10
                rightMargin: bars.side - 10
                model: bar.ids
                reuseItems: true

                readonly property real step: bars.cellWidth * bars.shrink
                readonly property real lowest: -leftMargin
                readonly property real highest: Math.max(lowest, contentWidth - width + rightMargin)

                // Show from about x, lined up so the first thumbnail on screen is whole
                function scrollTo(x) {
                    var to = Math.round((x + leftMargin) / step) * step - leftMargin;
                    if (x >= highest - step / 2) {
                        to = highest;
                    }
                    contentX = Math.max(lowest, Math.min(highest, to));
                }

                delegate: Item {
                    required property var modelData
                    width: row.step
                    height: row.height

                    ContentEntriesGridItem {
                        anchors.fill: parent
                        entry: Library.entryForId(parent.modelData)
                        selected: bars.selectionSize >= 0 && bars.isSelected(parent.modelData)
                    }
                }
            }

            // Taps, holds and drags over the bar. A drag moves nothing until it has gone
            // bars.scrollAfter; then, when the finger lifts, it moves things once by its length:
            // the bar for a sideways drag, the page for an up or down one. The library's own
            // swipe handling would otherwise take the touch as soon as it moves, so it is kept
            // from doing so, and the page is moved here instead.
            MouseArea {
                anchors.fill: parent

                property real startX: 0
                property real startY: 0
                property bool sideways: false
                property bool upDown: false

                preventStealing: true

                // Move the library page by `by` (up for a drag up), as far as it goes
                function scrollPage(by) {
                    if (typeof gridView === "undefined" || !gridView) {
                        return;
                    }
                    var top = gridView.originY;
                    var bottom = gridView.originY + gridView.contentHeight - gridView.height;
                    if (bottom <= top) {
                        return;
                    }
                    gridView.contentY = Math.max(top, Math.min(bottom, gridView.contentY - by));
                }

                function idAt(x, y) {
                    var index = row.indexAt(x + row.contentX, y + row.contentY);
                    return index >= 0 ? bar.ids[index] : "";
                }

                onPressed: (mouse) => {
                    startX = mouse.x;
                    startY = mouse.y;
                    sideways = false;
                    upDown = false;
                }
                onPositionChanged: (mouse) => {
                    if (sideways || upDown) {
                        return;
                    }
                    var across = Math.abs(mouse.x - startX);
                    var down = Math.abs(mouse.y - startY);
                    if (across >= bars.scrollAfter && across > down) {
                        sideways = true;
                    } else if (down >= bars.scrollAfter && down >= across) {
                        upDown = true;
                    }
                }
                onReleased: (mouse) => {
                    if (sideways) {
                        row.scrollTo(row.contentX - (mouse.x - startX));
                    } else if (upDown) {
                        scrollPage(mouse.y - startY);
                    }
                }
                onClicked: (mouse) => {
                    if (sideways || upDown) {
                        return;
                    }
                    var id = idAt(mouse.x, mouse.y);
                    if (!id) {
                        return;
                    }
                    if (bars.selecting) {
                        bars.toggleSelected(id);
                    } else {
                        bars.openDocument(id);
                    }
                }
                onPressAndHold: (mouse) => {
                    if (sideways || upDown) {
                        return;
                    }
                    var id = idAt(mouse.x, mouse.y);
                    if (id) {
                        bars.toggleSelected(id);
                    }
                }
            }
        }

        // The scroll bar: tap anywhere on it to go there, or drag the dot along it (the bar
        // moves when the finger lifts). Only there when the thumbnails do not all fit.
        Item {
            id: scrollBar
            visible: rowArea.visible && row.highest > row.lowest + 1
            x: bars.side
            width: parent.width - 2 * bars.side
            // Drawn 9 px thin, but the touch area stays this tall, so it is still easy to hit
            height: visible ? 40 : 0

            readonly property real span: row.highest - row.lowest
            readonly property real dotWidth: Math.max(80, width * row.width / Math.max(1, row.contentWidth + row.leftMargin + row.rightMargin))

            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                height: 9
                color: "#bbbbbb"
            }

            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                x: scrollBar.span > 0 ? (row.contentX - row.lowest) / scrollBar.span * (scrollBar.width - width) : 0
                width: scrollBar.dotWidth
                height: 9
                color: "black"
            }

            MouseArea {
                // A taller touch area than the line, so it is easy to hit
                anchors.fill: parent
                anchors.topMargin: -16
                anchors.bottomMargin: -16
                preventStealing: true

                onReleased: (mouse) => {
                    var room = scrollBar.width - scrollBar.dotWidth;
                    var along = room > 0 ? (mouse.x - scrollBar.dotWidth / 2) / room : 0;
                    along = Math.max(0, Math.min(1, along));
                    row.scrollTo(row.lowest + along * scrollBar.span);
                }
            }
        }

        // A line under the bar, to set it apart from what follows
        Rectangle {
            x: bars.side
            width: parent.width - 2 * bars.side
            height: 2
            color: "#999999"
        }

        Item { width: 1; height: 16 }
    }

    Bar {
        title: "Recents"
        ids: recents.entryIds
        emptyText: "Notebooks you open show up here."
    }

    Bar {
        title: "Favourites"
        ids: favourites.entryIds
        emptyText: "Star a notebook to keep it here."
    }
}
