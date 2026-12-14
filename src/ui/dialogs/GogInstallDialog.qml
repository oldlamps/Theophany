import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import Qt5Compat.GraphicalEffects
import Theophany.Bridge 1.0
import "../components"
import "../style"

Dialog {
    id: root

    // Set by caller before open()
    property string slug: ""
    property string gameTitle: ""
    property var appSettings
    property var storeBridge
    property var platformModel

    property string defaultInstallDir: appSettings
        ? (appSettings.defaultInstallLocation || "~/Games")
        : "~/Games"
    property string defaultPrefixDir: appSettings
        ? (appSettings.defaultProtonPrefix || "~/Games/theophany/default")
        : "~/Games/theophany/default"

    property string defaultRunner: ""
    property bool isInstalling: false
    property bool loading: false
    property string installSizeStr: ""
    property double windowsSizeBytes: 0
    property double linuxSizeBytes: 0
    property string windowsFolderName: ""
    property string linuxFolderName: ""
    property string currentFolderName: ""
    property var windowsDlcs: []
    property var linuxDlcs: []
    property var currentDlcs: []
    readonly property bool isWindowsSelected: (platformCombo.currentValue !== "linux")

    function rebuildPlatformOptions() {
        osPlatformModel.clear();
        if (windowsSizeBytes > 0 || linuxSizeBytes <= 0) {
            osPlatformModel.append({ "name": "Windows (Galaxy)", "value": "windows" });
        }
        if (linuxSizeBytes > 0) {
            osPlatformModel.append({ "name": "Linux (Galaxy)", "value": "linux" });
        }
        platformCombo.currentIndex = 0;
    }

    function formatBytes(bytes) {
        if (isNaN(bytes) || bytes <= 0) return "Unknown";
        var mb = bytes / (1024 * 1024);
        if (mb >= 1024) {
            return (mb / 1024).toFixed(2) + " GB";
        }
        return mb.toFixed(2) + " MB";
    }

    function updateDisplayedSize() {
        var isLinux = !root.isWindowsSelected;
        var bytes = isLinux ? linuxSizeBytes : windowsSizeBytes;
        if (bytes <= 0) {
            bytes = isLinux ? windowsSizeBytes : linuxSizeBytes;
        }
        installSizeStr = formatBytes(bytes);

        var folder = isLinux ? linuxFolderName : windowsFolderName;
        if (!folder) {
            folder = isLinux ? windowsFolderName : linuxFolderName;
        }
        currentFolderName = folder || "";

        var dlcs = isLinux ? linuxDlcs : windowsDlcs;
        if (!dlcs || dlcs.length === 0) {
            dlcs = isLinux ? windowsDlcs : linuxDlcs;
        }
        currentDlcs = dlcs || [];
    }

    function getDefaultSubfolder() {
        var raw = (root.gameTitle && root.gameTitle.length > 0) ? root.gameTitle : root.slug;
        var safe = raw.replace(/[^a-zA-Z0-9_-]/g, "");
        return safe.length > 0 ? safe : root.slug;
    }

    function getGameSubfolder() {
        var currentText = installPathInput.text.trim().replace(/\/+$/, "");
        if (currentText.length > 0) {
            var lastSlash = currentText.lastIndexOf("/");
            if (lastSlash >= 0) {
                var candidate = currentText.substring(lastSlash + 1).trim();
                var cleanDefault = defaultInstallDir.replace(/\/+$/, "");
                var defaultBaseName = cleanDefault.substring(cleanDefault.lastIndexOf("/") + 1).trim();
                if (candidate.length > 0 && candidate.toLowerCase() !== defaultBaseName.toLowerCase()) {
                    return candidate;
                }
            }
        }
        return getDefaultSubfolder();
    }

    function combineBaseAndSubfolder(basePath, subfolder) {
        var cleanBase = basePath.toString().replace(/^file:\/\//, "").replace(/\/+$/, "");
        var cleanSub = (subfolder || "").toString().trim().replace(/^\/+/, "").replace(/\/+$/, "");
        if (!cleanSub) {
            return cleanBase;
        }
        var baseLower = cleanBase.toLowerCase();
        var subLower = cleanSub.toLowerCase();
        if (baseLower.endsWith("/" + subLower) || baseLower === subLower) {
            return cleanBase;
        }
        return cleanBase + "/" + cleanSub;
    }

    modal: true
    width: 620
    height: contentItem.implicitHeight
    x: (parent.width - width) / 2
    y: (parent.height - height) / 2
    standardButtons: Dialog.NoButton
    header: null

    onOpened: {
        isInstalling = false
        loading = true
        installSizeStr = ""
        windowsSizeBytes = 0
        linuxSizeBytes = 0
        windowsFolderName = ""
        linuxFolderName = ""
        currentFolderName = ""
        windowsDlcs = []
        linuxDlcs = []
        currentDlcs = []
        rebuildPlatformOptions()
        var safeTitle = getDefaultSubfolder()
        installPathInput.text = defaultInstallDir
        prefixInput.text = defaultPrefixDir.replace(/\/default$/, "/") + (safeTitle || root.slug)
        platformCombo.currentIndex = 0
        noDepsCheck.checked = false

        storeBridge.get_gog_app_info(root.slug);

        // Fetch existing runner/prefix if already set in Database
        var configStr = storeBridge.get_epic_config("gog-" + root.slug);
        try {
            var conf = JSON.parse(configStr);
            if (conf.prefix) prefixInput.text = conf.prefix;
            if (conf.runner) {
                defaultRunner = conf.runner;
                runnerCombo.currentIndex = runnerCombo.indexOfValue(conf.runner);
            } else {
                 if (appSettings && appSettings.defaultProtonRunner) {
                     runnerCombo.currentIndex = runnerCombo.indexOfValue(appSettings.defaultProtonRunner);
                 } else {
                     runnerCombo.currentIndex = 0;
                 }
            }
        } catch(e) { }
    }

    background: Rectangle {
        color: Theme.secondaryBackground
        border.color: Theme.border
        radius: 12

        layer.enabled: true
        layer.effect: DropShadow {
            transparentBorder: true
            color: Qt.rgba(0, 0, 0, 0.25)
            radius: 20
            samples: 41
        }
    }

    Connections {
        target: storeBridge
        
        function onGogAppInfoReceived(text) {
            loading = false;
            windowsSizeBytes = 0;
            linuxSizeBytes = 0;
            try {
                var info = JSON.parse(text);
                if (info.error) {
                    installSizeStr = "Unknown";
                    return;
                }
                if (info.windows_size !== undefined || info.linux_size !== undefined) {
                    windowsSizeBytes = Number(info.windows_size) || 0;
                    linuxSizeBytes = Number(info.linux_size) || 0;
                    windowsFolderName = info.windows_folder || info.folder_name || "";
                    linuxFolderName = info.linux_folder || info.folder_name || "";
                    windowsDlcs = info.windows_dlcs || info.dlcs || [];
                    linuxDlcs = info.linux_dlcs || [];
                    rebuildPlatformOptions();
                    updateDisplayedSize();
                    return;
                }
                if (info.size !== undefined) {
                    var sz = Number(info.size) || 0;
                    windowsSizeBytes = sz;
                    linuxSizeBytes = 0;
                    windowsFolderName = info.folder_name || "";
                    linuxFolderName = "";
                    windowsDlcs = info.dlcs || [];
                    linuxDlcs = [];
                    rebuildPlatformOptions();
                    updateDisplayedSize();
                    return;
                }
            } catch (e) {}

            // Fallback: sum all "size: <bytes>" matches in plain text
            var totalBytes = 0;
            var re = /size:\s*(\d+)/gi;
            var m;
            while ((m = re.exec(text)) !== null) {
                var val = parseInt(m[1], 10);
                if (!isNaN(val)) totalBytes += val;
            }
            windowsSizeBytes = totalBytes;
            linuxSizeBytes = totalBytes;
            updateDisplayedSize();
        }
    }

    ListModel { id: osPlatformModel }
    ListModel { id: protonVersionsModel }
    Component.onCompleted: {
        rebuildPlatformOptions()
        
        protonVersionsModel.clear()
        protonVersionsModel.append({ "name": "Default (umu-run choice)", "path": "" })
        protonVersionsModel.append({ "name": "Auto (GE-Proton)", "path": "GE-Proton" })
        if (root.platformModel) {
            try {
                var versions = JSON.parse(root.platformModel.getProtonVersions())
                for (var i = 0; i < versions.length; i++) {
                    protonVersionsModel.append(versions[i])
                }
            } catch(e) {}
        }
    }

    FolderDialog {
        id: installPathDialog
        title: "Select Base Installation Folder"
        onAccepted: installPathInput.text = installPathDialog.selectedFolder.toString().replace(/^file:\/\//, "")
    }

    FolderDialog {
        id: prefixPathDialog
        title: "Select Wine Prefix Folder"
        onAccepted: prefixInput.text = prefixPathDialog.selectedFolder.toString().replace("file://", "")
    }

    FolderDialog {
        id: importPathDialog
        title: "Select Existing GOG Game Folder (containing .info file)"
        onAccepted: {
            var path = importPathDialog.selectedFolder.toString().replace("file://", "")
            storeBridge.import_gog_game(root.slug, path)
            root.close()
        }
    }

    contentItem: Item {
        implicitHeight: mainLayout.implicitHeight + 40

        ColumnLayout {
            id: mainLayout
            anchors.fill: parent
            anchors.margins: 20
            spacing: 16

            // Header inside mainLayout so it never overlaps content
            Rectangle {
                id: headerRect
                Layout.fillWidth: true
                Layout.preferredHeight: 44
                color: "transparent"

                Label {
                    anchors.centerIn: parent
                    text: "INSTALL GOG GAME"
                    font.bold: true
                    font.pixelSize: 16
                    font.letterSpacing: 1
                    color: Theme.accent
                }

                Rectangle {
                    anchors.bottom: parent.bottom
                    width: parent.width - 20
                    anchors.horizontalCenter: parent.horizontalCenter
                    height: 1
                    color: Theme.border
                    opacity: 0.2
                }
            }

            // Title block
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 6

                Text {
                    text: "GAME INFORMATION"
                    color: Theme.accent
                    font.pixelSize: 10
                    font.bold: true
                    Layout.alignment: Qt.AlignHCenter
                }

                Rectangle {
                    Layout.fillWidth: true
                    height: 90
                    color: Theme.background
                    radius: 10
                    border.color: Theme.border
                    border.width: 1

                    ColumnLayout {
                        anchors.centerIn: parent
                        spacing: 8

                        Item {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 30
                            visible: root.loading

                            BusyIndicator {
                                anchors.centerIn: parent
                                running: root.loading
                                width: 24
                                height: 24
                            }
                        }

                        Text {
                            text: root.gameTitle || root.slug
                            color: Theme.text
                            font.pixelSize: 18
                            font.bold: true
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                            horizontalAlignment: Text.AlignHCenter
                            visible: !root.loading
                        }

                        RowLayout {
                            visible: !root.loading
                            Layout.alignment: Qt.AlignHCenter
                            spacing: 30
                            
                            ColumnLayout {
                                spacing: 4
                                Layout.alignment: Qt.AlignHCenter
                                Text { 
                                    text: "STORE"
                                    color: Theme.secondaryText
                                    font.pixelSize: 10
                                    font.bold: true
                                    Layout.alignment: Qt.AlignHCenter
                                }
                                Text { 
                                    text: "GOG (DRM-Free)"
                                    color: Theme.text
                                    font.pixelSize: 12
                                    Layout.alignment: Qt.AlignHCenter
                                    font.bold: true
                                }
                            }

                            ColumnLayout {
                                spacing: 4
                                Layout.alignment: Qt.AlignHCenter
                                Text { 
                                    text: "SIZE"
                                    color: Theme.secondaryText
                                    font.pixelSize: 10
                                    font.bold: true
                                    Layout.alignment: Qt.AlignHCenter
                                }
                                Text { 
                                    text: root.installSizeStr !== "" ? root.installSizeStr : "..."
                                    color: Theme.text
                                    font.pixelSize: 12
                                    Layout.alignment: Qt.AlignHCenter
                                    font.bold: true
                                }
                            }
                        }
                    }
                }
            }

            // Configuration
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 12

                Text {
                    text: "INSTALLATION CONFIGURATION"
                    color: Theme.accent
                    font.pixelSize: 10
                    font.bold: true
                }

                GridLayout {
                    columns: 3
                    rowSpacing: 15
                    columnSpacing: 15
                    Layout.fillWidth: true

                    // Install path
                    Label {
                        text: "Install Location"
                        color: Theme.secondaryText
                        font.bold: true
                        font.pixelSize: 11
                        Layout.alignment: Qt.AlignVCenter
                    }
                    TheophanyTextField {
                        id: installPathInput
                        placeholderText: "~/Games (gogdl creates game subfolder inside)"
                        Layout.fillWidth: true
                    }
                    TheophanyButton {
                        text: "Browse"
                        Layout.preferredHeight: 38
                        onClicked: installPathDialog.open()
                    }

                    // Final resolved install path preview
                    Label {
                        text: "Final Path"
                        color: Theme.secondaryText
                        font.bold: true
                        font.pixelSize: 11
                        Layout.alignment: Qt.AlignVCenter
                    }
                    Label {
                        Layout.columnSpan: 2
                        Layout.fillWidth: true
                        text: root.loading
                            ? "Resolving..."
                            : combineBaseAndSubfolder(installPathInput.text || defaultInstallDir, root.currentFolderName || getDefaultSubfolder())
                        color: Theme.secondaryText
                        font.pixelSize: 11
                        elide: Text.ElideMiddle
                    }

                    // Platform
                    Label {
                        text: "Platform"
                        color: Theme.secondaryText
                        font.bold: true
                        font.pixelSize: 11
                        Layout.alignment: Qt.AlignVCenter
                    }
                    TheophanyComboBox {
                        id: platformCombo
                        Layout.columnSpan: 2
                        Layout.fillWidth: true
                        model: osPlatformModel
                        textRole: "name"
                        valueRole: "value"
                        enabled: osPlatformModel.count > 1
                        onCurrentIndexChanged: if (!root.loading) root.updateDisplayedSize()
                    }

                    // Runner (only relevant for Windows builds)
                    Label {
                        text: "Runner"
                        color: Theme.secondaryText
                        font.bold: true
                        font.pixelSize: 11
                        Layout.alignment: Qt.AlignVCenter
                        visible: root.isWindowsSelected
                    }
                    TheophanyComboBox {
                        id: runnerCombo
                        Layout.columnSpan: 2
                        Layout.fillWidth: true
                        model: protonVersionsModel
                        textRole: "name"
                        valueRole: "path"
                        visible: root.isWindowsSelected
                    }

                    // Wine Prefix (only relevant for Windows builds)
                    Label {
                        text: "Wine Prefix"
                        color: Theme.secondaryText
                        font.bold: true
                        font.pixelSize: 11
                        Layout.alignment: Qt.AlignVCenter
                        visible: root.isWindowsSelected   // Windows only
                    }
                    TheophanyTextField {
                        id: prefixInput
                        placeholderText: "~/Games/theophany/<game>"
                        Layout.fillWidth: true
                        visible: root.isWindowsSelected
                    }
                    TheophanyButton {
                        text: "Browse"
                        Layout.preferredHeight: 38
                        onClicked: prefixPathDialog.open()
                        visible: root.isWindowsSelected
                    }
                }

                TheophanyCheckBox {
                    id: noDepsCheck
                    text: root.currentDlcs.length > 0
                          ? ("Skip DLCs (" + root.currentDlcs.length + " included by default)")
                          : "Skip DLCs (--skip-dlcs)"
                    checked: false
                }

                Rectangle {
                    visible: root.currentDlcs.length > 0
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.min(96, dlcColumn.implicitHeight + 16)
                    radius: 8
                    color: Theme.background
                    border.color: Theme.border
                    border.width: 1
                    opacity: noDepsCheck.checked ? 0.45 : 1.0
                    clip: true

                    Flickable {
                        anchors.fill: parent
                        anchors.margins: 8
                        contentHeight: dlcColumn.implicitHeight
                        clip: true

                        ColumnLayout {
                            id: dlcColumn
                            width: parent.width
                            spacing: 4

                            Repeater {
                                model: root.currentDlcs
                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 8
                                    Text {
                                        text: "• " + (modelData.title || modelData.id || "DLC")
                                        color: Theme.text
                                        font.pixelSize: 11
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }
                                    Text {
                                        text: (modelData.size && modelData.size > 0) ? root.formatBytes(modelData.size) : ""
                                        color: Theme.secondaryText
                                        font.pixelSize: 11
                                        visible: text !== ""
                                    }
                                }
                            }
                        }
                    }
                }
            }

            Item { Layout.fillHeight: true; Layout.minimumHeight: 10 }

            RowLayout {
                Layout.fillWidth: true
                spacing: 12

                TheophanyButton {
                    text: "Cancel"
                    Layout.preferredWidth: 100
                    Layout.preferredHeight: 45
                    onClicked: root.close()
                }

                Item { Layout.fillWidth: true }

                TheophanyButton {
                    text: "Import Existing"
                    Layout.preferredHeight: 45
                    enabled: !root.isInstalling
                    onClicked: {
                        // Save prefix and runner to pc_config for this ROM if Windows
                        if (root.isWindowsSelected) {
                            var runner = runnerCombo.currentValue;
                            if (runner === undefined) runner = "";
                            var prefix = prefixInput.text.trim()
                            if (prefix !== "" || runner !== "") {
                                var romId = "gog-" + root.slug
                                if (typeof storeBridge !== "undefined")
                                    storeBridge.save_epic_config(romId, runner, prefix)
                            }
                        }
                        importPathDialog.open()
                    }
                }

                TheophanyButton {
                    text: "Install Now"
                    primary: true
                    Layout.preferredWidth: 160
                    Layout.preferredHeight: 45
                    enabled: !root.isInstalling
                    onClicked: {
                        var path = installPathInput.text.trim()
                        if (path === "") path = defaultInstallDir

                        var platform = osPlatformModel.get(platformCombo.currentIndex).value

                        // Save prefix and runner to pc_config for this ROM if Windows
                        if (root.isWindowsSelected) {
                            var runner = runnerCombo.currentValue;
                            if (runner === undefined) runner = "";
                            var prefix = prefixInput.text.trim()
                            if (prefix !== "" || runner !== "") {
                                // Reuse store_bridge's save_epic_config pattern
                                var romId = "gog-" + root.slug
                                if (typeof storeBridge !== "undefined")
                                    storeBridge.save_epic_config(romId, runner, prefix)
                            }
                        }

                        root.isInstalling = true

                        storeBridge.install_gog_game(root.slug, path, platform, noDepsCheck.checked)
                        root.close()
                    }
                }
            }
        }
    }
}

