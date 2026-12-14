import QtQuick
import QtQuick.Window
import QtQuick.Controls
import QtQuick.Templates as T
import "../style"
import Qt5Compat.GraphicalEffects

T.Menu {
    id: control

    readonly property bool isCompact: Theme.contextMenuStyle === "Compact"

    implicitWidth: Math.max(implicitBackgroundWidth + leftInset + rightInset,
                            contentItem.implicitWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset,
                             contentItem.implicitHeight + topPadding + bottomPadding)

    padding: isCompact ? 4 : 6
    spacing: isCompact ? 1 : 2
    
    delegate: TheophanyMenuItem { }

    contentItem: ListView {
        implicitWidth: control.isCompact ? 175 : 200
        implicitHeight: contentHeight
        model: control.contentModel
        interactive: Window.window ? contentHeight > Window.window.height : false
        clip: true
        currentIndex: control.currentIndex

        ScrollIndicator.vertical: ScrollIndicator {}
    }

    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200; easing.type: Easing.OutQuad }
        NumberAnimation { property: "scale"; from: 0.95; to: 1; duration: 200; easing.type: Easing.OutBack }
    }

    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 150; easing.type: Easing.InQuad }
        NumberAnimation { property: "scale"; from: 1; to: 0.95; duration: 150; easing.type: Easing.InQuad }
    }

    background: Rectangle {
        implicitWidth: control.isCompact ? 175 : 200
        implicitHeight: control.isCompact ? 28 : 40
        color: Qt.rgba(Theme.sidebar.r, Theme.sidebar.g, Theme.sidebar.b, 0.98)
        border.color: Qt.rgba(1, 1, 1, 0.15)
        border.width: 1
        radius: control.isCompact ? 7 : 10

        layer.enabled: true
        layer.effect: DropShadow {
            transparentBorder: true
            color: "#60000000"
            radius: 12
            samples: 17
            verticalOffset: 6
        }
    }
    property real _anchorY: 0

    function ensureFlipped(useSavedAnchor) {
        // Force layout to ensure contentHeight is up-to-date for current items & density
        if (contentItem) contentItem.forceLayout()

        var win = control.window
        if (!win && parent) win = parent.Window.window
        if (!win || !parent) return

        if (!useSavedAnchor) {
            control._anchorY = control.y
        }

        var contentH = contentItem ? contentItem.contentHeight : 0
        var h = contentH > 0 ? (contentH + topPadding + bottomPadding) : (implicitHeight > 0 ? implicitHeight : height)
        var winHeight = win.height

        // Map the intended menu origin (mouse click position) into window coordinates
        var anchorGlobalY = parent.mapToItem(null, 0, control._anchorY).y

        // Check if opening downwards from the mouse position exceeds the window bottom
        if (anchorGlobalY + h > winHeight - 10) {
            // Flip upwards so the bottom of the menu aligns with the mouse position
            var targetGlobalY = anchorGlobalY - h
            if (targetGlobalY < 10) {
                targetGlobalY = Math.max(10, winHeight - h - 10)
            }
            var localPos = parent.mapFromItem(null, 0, targetGlobalY)
            control.y = localPos.y
        } else {
            control.y = control._anchorY
        }
    }

    onAboutToShow: ensureFlipped(false)
    onOpened: ensureFlipped(true)
}
