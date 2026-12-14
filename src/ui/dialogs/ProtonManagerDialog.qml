import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Qt5Compat.GraphicalEffects
import Theophany.Bridge 1.0
import "../style"
import "../components"

Dialog {
    id: root
    title: "Proton Runner Manager"
    modal: true
    focus: true
    header: null

    x: (parent.width - width) / 2
    y: (parent.height - height) / 2
    width: 820
    height: 680

    signal runnersChanged()

    property string toolsDir: ""
    property bool fetchingReleases: false
    property bool isInstalling: false
    property string activeChannel: ""
    property real downloadProgressValue: 0.0
    property string downloadSizeText: ""
    property string downloadStatusText: ""
    property string statusBannerText: ""
    property bool statusBannerIsError: false

    property var geReleases: []
    property var cachyReleases: []
    property string geLatestTag: ""
    property string cachyLatestTag: ""
    property string geInstalledVersion: ""
    property string cachyInstalledVersion: ""
    property string pendingRemoveFolder: ""

    ListModel { id: installedRunnersModel }
    ListModel { id: specificVersionsModel }

    ProtonManager {
        id: protonManager

        onReleasesFetched: (json) => {
            root.fetchingReleases = false
            try {
                var data = JSON.parse(json)
                root.geReleases = data.ge_proton || []
                root.cachyReleases = data.proton_cachyos || []
                root.geLatestTag = root.geReleases.length > 0 ? root.geReleases[0].tag_name : ""
                root.cachyLatestTag = root.cachyReleases.length > 0 ? root.cachyReleases[0].tag_name : ""
                root.rebuildSpecificVersions()
                if (data.warnings && data.warnings.length > 0) {
                    root.statusBannerText = data.warnings.join(" | ")
                    root.statusBannerIsError = true
                }
            } catch (e) {
                root.statusBannerText = "Failed to parse release list: " + e
                root.statusBannerIsError = true
            }
        }

        onDownloadProgress: (channel, progress, sizeText, status) => {
            root.activeChannel = channel
            root.downloadProgressValue = progress
            root.downloadSizeText = sizeText
            root.downloadStatusText = status
        }

        onInstallFinished: (success, channel, message) => {
            root.isInstalling = false
            root.activeChannel = ""
            root.downloadProgressValue = 0.0
            root.downloadSizeText = ""
            root.downloadStatusText = ""
            root.statusBannerText = message
            root.statusBannerIsError = !success
            if (success) {
                root.refreshInstalled()
                root.runnersChanged()
            }
        }

        onRunnerRemoved: (success, message) => {
            root.statusBannerText = message
            root.statusBannerIsError = !success
            if (success) {
                root.refreshInstalled()
                root.runnersChanged()
            }
        }

        onErrorOccurred: (message) => {
            root.fetchingReleases = false
            root.statusBannerText = message
            root.statusBannerIsError = true
        }
    }

    Timer {
        interval: 100
        running: root.visible
        repeat: true
        onTriggered: protonManager.checkAsyncResponses()
    }

    function refreshInstalled() {
        root.toolsDir = protonManager.getCompatibilityToolsDir()
        installedRunnersModel.clear()
        root.geInstalledVersion = ""
        root.cachyInstalledVersion = ""

        try {
            var list = JSON.parse(protonManager.listInstalledRunners())
            for (var i = 0; i < list.length; i++) {
                var item = list[i]
                installedRunnersModel.append(item)
                if (item.folder_name === "GE-Proton-latest") {
                    root.geInstalledVersion = item.version || item.folder_name
                } else if (item.folder_name === "Proton-CachyOS-latest") {
                    root.cachyInstalledVersion = item.version || item.folder_name
                }
            }
        } catch (e) {}
    }

    function rebuildSpecificVersions() {
        specificVersionsModel.clear()
        var list = sourceCombo.currentIndex === 0 ? root.geReleases : root.cachyReleases
        for (var i = 0; i < list.length; i++) {
            specificVersionsModel.append({
                "tag_name": list[i].tag_name,
                "asset_name": list[i].asset_name
            })
        }
        if (specificVersionsModel.count > 0) {
            versionCombo.currentIndex = 0
        }
    }

    function refreshAll() {
        root.statusBannerText = ""
        root.statusBannerIsError = false
        root.refreshInstalled()
        root.fetchingReleases = true
        protonManager.fetchReleases()
    }

    onOpened: {
        root.refreshAll()
    }

    background: Rectangle {
        color: Theme.secondaryBackground
        border.color: Theme.border
        border.width: 1
        radius: 12

        layer.enabled: true
        layer.effect: DropShadow {
            transparentBorder: true
            color: "#40000000"
            radius: 20
            samples: 41
        }
    }

    contentItem: ColumnLayout {
        anchors.fill: parent
        anchors.margins: 24
        spacing: 16

        // --- Header ---
        RowLayout {
            Layout.fillWidth: true
            spacing: 12

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                Text {
                    text: "Proton Runner Manager"
                    font.bold: true
                    color: Theme.text
                    font.pixelSize: 22
                }
                Text {
                    text: root.toolsDir
                    color: Theme.secondaryText
                    font.pixelSize: 11
                    elide: Text.ElideMiddle
                    Layout.fillWidth: true
                }
            }

            TheophanyButton {
                text: "Open Folder"
                iconEmoji: "📂"
                Layout.preferredHeight: 34
                onClicked: protonManager.openRunnersFolder()
            }

            TheophanyButton {
                text: root.fetchingReleases ? "Checking..." : "Refresh"
                iconEmoji: "🔄"
                enabled: !root.fetchingReleases && !root.isInstalling
                Layout.preferredHeight: 34
                onClicked: root.refreshAll()
            }

            TheophanyButton {
                text: "✕"
                Layout.preferredWidth: 34
                Layout.preferredHeight: 34
                onClicked: root.close()
            }
        }

        // --- Status Banner ---
        Rectangle {
            visible: root.statusBannerText !== ""
            Layout.fillWidth: true
            Layout.preferredHeight: statusText.implicitHeight + 16
            radius: 8
            color: root.statusBannerIsError ? "#33ff5555" : "#224caf50"
            border.color: root.statusBannerIsError ? "#ff5555" : "#4caf50"
            border.width: 1

            RowLayout {
                anchors.fill: parent
                anchors.margins: 8
                spacing: 10
                Text {
                    id: statusText
                    text: root.statusBannerText
                    color: Theme.text
                    font.pixelSize: 12
                    wrapMode: Text.WordWrap
                    Layout.fillWidth: true
                }
                TheophanyButton {
                    text: "✕"
                    Layout.preferredWidth: 24
                    Layout.preferredHeight: 24
                    onClicked: root.statusBannerText = ""
                }
            }
        }

        // --- Active Download / Extraction Progress ---
        Rectangle {
            visible: root.isInstalling
            Layout.fillWidth: true
            Layout.preferredHeight: 74
            radius: 10
            color: Theme.background
            border.color: Theme.accent
            border.width: 1

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 12
                spacing: 8

                RowLayout {
                    Layout.fillWidth: true
                    Text {
                        text: root.activeChannel + " — " + (root.downloadStatusText !== "" ? root.downloadStatusText : "Preparing...")
                        color: Theme.text
                        font.bold: true
                        font.pixelSize: 13
                        Layout.fillWidth: true
                    }
                    Text {
                        text: root.downloadSizeText + (root.downloadProgressValue > 0 ? " (" + Math.round(root.downloadProgressValue * 100) + "%)" : "")
                        color: Theme.secondaryText
                        font.pixelSize: 12
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 8
                    radius: 4
                    color: Theme.secondaryBackground

                    Rectangle {
                        height: parent.height
                        width: Math.max(8, parent.width * root.downloadProgressValue)
                        radius: 4
                        color: Theme.accent
                        Behavior on width { NumberAnimation { duration: 120 } }
                    }
                }
            }
        }

        // --- Latest Channels Section ---
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 8

            Text {
                text: "Managed Latest Channels (Heroic-style)"
                color: Theme.secondaryText
                font.bold: true
                font.pixelSize: 12
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 12

                // GE-Proton-latest Card
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 145
                    radius: 10
                    color: Theme.background
                    border.color: Theme.border
                    border.width: 1

                    property bool isInstalled: root.geInstalledVersion !== ""
                    property bool hasUpdate: isInstalled && root.geLatestTag !== "" && root.geInstalledVersion !== root.geLatestTag

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 8

                        RowLayout {
                            Layout.fillWidth: true
                            Text {
                                text: "GE-Proton-latest"
                                color: Theme.text
                                font.bold: true
                                font.pixelSize: 15
                                Layout.fillWidth: true
                            }
                            Rectangle {
                                radius: 10
                                color: parent.parent.parent.hasUpdate ? "#33ffaa00" : (parent.parent.parent.isInstalled ? "#224caf50" : "#22ffffff")
                                border.color: parent.parent.parent.hasUpdate ? "#ffaa00" : (parent.parent.parent.isInstalled ? "#4caf50" : Theme.border)
                                border.width: 1
                                Layout.preferredWidth: geBadgeText.implicitWidth + 14
                                Layout.preferredHeight: 22
                                Text {
                                    id: geBadgeText
                                    anchors.centerIn: parent
                                    text: parent.parent.parent.parent.hasUpdate ? "Update Available" : (parent.parent.parent.parent.isInstalled ? "Up to Date" : "Not Installed")
                                    color: parent.parent.parent.parent.hasUpdate ? "#ffaa00" : (parent.parent.parent.parent.isInstalled ? "#4caf50" : Theme.secondaryText)
                                    font.pixelSize: 10
                                    font.bold: true
                                }
                            }
                        }

                        Text {
                            text: "Installed: " + (root.geInstalledVersion !== "" ? root.geInstalledVersion : "None")
                            color: Theme.secondaryText
                            font.pixelSize: 12
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                        Text {
                            text: "Latest: " + (root.fetchingReleases ? "Checking..." : (root.geLatestTag !== "" ? root.geLatestTag : "Unavailable"))
                            color: Theme.secondaryText
                            font.pixelSize: 12
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }

                        Item { Layout.fillHeight: true }

                        TheophanyButton {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 32
                            primary: !parent.parent.isInstalled || parent.parent.hasUpdate
                            enabled: !root.isInstalling && root.geLatestTag !== ""
                            text: parent.parent.hasUpdate ? ("Update to " + root.geLatestTag) : (parent.parent.isInstalled ? "Reinstall Latest" : "Install Latest")
                            onClicked: {
                                root.isInstalling = true
                                root.statusBannerText = ""
                                root.downloadProgressValue = 0.0
                                root.downloadStatusText = "Starting..."
                                protonManager.installLatest("ge-proton")
                            }
                        }
                    }
                }

                // Proton-CachyOS-latest Card
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 145
                    radius: 10
                    color: Theme.background
                    border.color: Theme.border
                    border.width: 1

                    property bool isInstalled: root.cachyInstalledVersion !== ""
                    property bool hasUpdate: isInstalled && root.cachyLatestTag !== "" && root.cachyInstalledVersion !== root.cachyLatestTag

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 8

                        RowLayout {
                            Layout.fillWidth: true
                            Text {
                                text: "Proton-CachyOS-latest"
                                color: Theme.text
                                font.bold: true
                                font.pixelSize: 15
                                Layout.fillWidth: true
                            }
                            Rectangle {
                                radius: 10
                                color: parent.parent.parent.hasUpdate ? "#33ffaa00" : (parent.parent.parent.isInstalled ? "#224caf50" : "#22ffffff")
                                border.color: parent.parent.parent.hasUpdate ? "#ffaa00" : (parent.parent.parent.isInstalled ? "#4caf50" : Theme.border)
                                border.width: 1
                                Layout.preferredWidth: cachyBadgeText.implicitWidth + 14
                                Layout.preferredHeight: 22
                                Text {
                                    id: cachyBadgeText
                                    anchors.centerIn: parent
                                    text: parent.parent.parent.parent.hasUpdate ? "Update Available" : (parent.parent.parent.parent.isInstalled ? "Up to Date" : "Not Installed")
                                    color: parent.parent.parent.parent.hasUpdate ? "#ffaa00" : (parent.parent.parent.parent.isInstalled ? "#4caf50" : Theme.secondaryText)
                                    font.pixelSize: 10
                                    font.bold: true
                                }
                            }
                        }

                        Text {
                            text: "Installed: " + (root.cachyInstalledVersion !== "" ? root.cachyInstalledVersion : "None")
                            color: Theme.secondaryText
                            font.pixelSize: 12
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                        Text {
                            text: "Latest: " + (root.fetchingReleases ? "Checking..." : (root.cachyLatestTag !== "" ? root.cachyLatestTag : "Unavailable"))
                            color: Theme.secondaryText
                            font.pixelSize: 12
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }

                        Item { Layout.fillHeight: true }

                        TheophanyButton {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 32
                            primary: !parent.parent.isInstalled || parent.parent.hasUpdate
                            enabled: !root.isInstalling && root.cachyLatestTag !== ""
                            text: parent.parent.hasUpdate ? ("Update to " + root.cachyLatestTag) : (parent.parent.isInstalled ? "Reinstall Latest" : "Install Latest")
                            onClicked: {
                                root.isInstalling = true
                                root.statusBannerText = ""
                                root.downloadProgressValue = 0.0
                                root.downloadStatusText = "Starting..."
                                protonManager.installLatest("proton-cachyos")
                            }
                        }
                    }
                }
            }
        }

        // --- Install Specific Version ---
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: 56
            radius: 10
            color: Theme.background
            border.color: Theme.border
            border.width: 1

            RowLayout {
                anchors.fill: parent
                anchors.margins: 10
                spacing: 10

                Text {
                    text: "Specific Release:"
                    color: Theme.secondaryText
                    font.pixelSize: 12
                    font.bold: true
                }

                TheophanyComboBox {
                    id: sourceCombo
                    Layout.preferredWidth: 160
                    model: ["GE-Proton", "Proton-CachyOS"]
                    onCurrentIndexChanged: root.rebuildSpecificVersions()
                }

                TheophanyComboBox {
                    id: versionCombo
                    Layout.fillWidth: true
                    model: specificVersionsModel
                    textRole: "tag_name"
                    enabled: specificVersionsModel.count > 0
                }

                TheophanyCheckBox {
                    id: installAsLatestCheck
                    text: "Install as *-latest"
                    checked: false
                }

                TheophanyButton {
                    text: "Install"
                    Layout.preferredHeight: 32
                    Layout.preferredWidth: 90
                    enabled: !root.isInstalling && specificVersionsModel.count > 0 && versionCombo.currentIndex >= 0
                    onClicked: {
                        var src = sourceCombo.currentIndex === 0 ? "ge-proton" : "proton-cachyos"
                        var tag = specificVersionsModel.get(versionCombo.currentIndex).tag_name
                        root.isInstalling = true
                        root.statusBannerText = ""
                        root.downloadProgressValue = 0.0
                        root.downloadStatusText = "Starting..."
                        protonManager.installSpecific(src, tag, installAsLatestCheck.checked)
                    }
                }
            }
        }

        // --- Installed Runners List ---
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 8

            RowLayout {
                Layout.fillWidth: true
                Text {
                    text: "Installed Runners (" + installedRunnersModel.count + ")"
                    color: Theme.secondaryText
                    font.bold: true
                    font.pixelSize: 12
                    Layout.fillWidth: true
                }
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 10
                color: Theme.background
                border.color: Theme.border
                border.width: 1

                ListView {
                    id: runnersListView
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 6
                    clip: true
                    model: installedRunnersModel

                    ScrollBar.vertical: TheophanyScrollBar {}

                    delegate: Rectangle {
                        width: runnersListView.width - 12
                        height: 52
                        radius: 8
                        color: Theme.secondaryBackground
                        border.color: Theme.border
                        border.width: 1

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 12
                            anchors.rightMargin: 10
                            spacing: 10

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                RowLayout {
                                    spacing: 8
                                    Text {
                                        text: model.folder_name
                                        color: Theme.text
                                        font.bold: true
                                        font.pixelSize: 13
                                    }
                                    Rectangle {
                                        visible: model.is_latest_channel
                                        radius: 8
                                        color: "#22" + Theme.accent.toString().substring(1)
                                        border.color: Theme.accent
                                        border.width: 1
                                        Layout.preferredWidth: latestPillText.implicitWidth + 12
                                        Layout.preferredHeight: 18
                                        Text {
                                            id: latestPillText
                                            anchors.centerIn: parent
                                            text: "Latest Channel"
                                            color: Theme.accent
                                            font.pixelSize: 10
                                            font.bold: true
                                        }
                                    }
                                }
                                Text {
                                    text: "Version: " + model.version
                                    color: Theme.secondaryText
                                    font.pixelSize: 11
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                            }

                            TheophanyButton {
                                text: "Remove"
                                Layout.preferredHeight: 30
                                enabled: !root.isInstalling
                                onClicked: {
                                    root.pendingRemoveFolder = model.folder_name
                                    confirmRemoveDialog.open()
                                }
                            }
                        }
                    }

                    Text {
                        anchors.centerIn: parent
                        visible: installedRunnersModel.count === 0
                        text: "No runners found in compatibilitytools.d.\nUse the buttons above to install GE-Proton-latest or Proton-CachyOS-latest."
                        color: Theme.secondaryText
                        horizontalAlignment: Text.AlignHCenter
                        font.pixelSize: 13
                    }
                }
            }
        }
    }

    // --- Confirm Remove Dialog ---
    Dialog {
        id: confirmRemoveDialog
        modal: true
        x: (parent.width - width) / 2
        y: (parent.height - height) / 2
        width: 400
        padding: 20
        header: null

        background: Rectangle {
            color: Theme.secondaryBackground
            border.color: Theme.border
            border.width: 1
            radius: 10
        }

        contentItem: ColumnLayout {
            spacing: 16
            Text {
                text: "Remove Proton Runner?"
                color: Theme.text
                font.bold: true
                font.pixelSize: 16
            }
            Text {
                text: "Are you sure you want to delete \"" + root.pendingRemoveFolder + "\" from compatibilitytools.d?"
                color: Theme.secondaryText
                font.pixelSize: 13
                wrapMode: Text.WordWrap
                Layout.fillWidth: true
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                TheophanyButton {
                    text: "Cancel"
                    onClicked: confirmRemoveDialog.close()
                }
                TheophanyButton {
                    text: "Remove"
                    primary: true
                    onClicked: {
                        confirmRemoveDialog.close()
                        protonManager.removeRunner(root.pendingRemoveFolder)
                    }
                }
            }
        }
    }
}
