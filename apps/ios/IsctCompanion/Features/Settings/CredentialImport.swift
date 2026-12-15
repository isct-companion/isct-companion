import AVFoundation
import IsctCore
import PhotosUI
import SwiftUI
import Vision
import VisionKit

// Ways to bring a school second factor onto the phone. Parsing (authenticator
// links and transfers) and recognition (Matrix OCR) are Core's; the shell only
// turns the camera or a photo into text or image bytes.

/// One row of equal tiles, icon over a short label, one per source. A bordered
/// HStack sized each button to its label, so they wrapped unevenly.
private struct SourceTiles<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        HStack(spacing: Theme.space4) { content }
            .buttonStyle(SourceTile())
            .fixedSize(horizontal: false, vertical: true)
    }
}

private struct SourceTile: ButtonStyle {
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .labelStyle(TileLabel())
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .padding(.vertical, Theme.space5)
            .foregroundStyle(enabled ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            .background(Color(.tertiarySystemFill), in: RoundedRectangle(cornerRadius: Theme.radiusControl, style: .continuous))
            .contentShape(Rectangle())
            .opacity(configuration.isPressed ? 0.6 : 1)
    }
}

private struct TileLabel: LabelStyle {
    func makeBody(configuration: Configuration) -> some View { Tile(configuration: configuration) }

    private struct Tile: View {
        let configuration: LabelStyleConfiguration
        // Symbols differ in height; a fixed slot keeps the labels on one line.
        @ScaledMetric(relativeTo: .title3) private var icon: CGFloat = 26

        var body: some View {
            VStack(spacing: Theme.space2) {
                configuration.icon.font(.title3).frame(height: icon)
                configuration.title.font(.caption).lineLimit(1).minimumScaleFactor(0.7)
            }
            .padding(.horizontal, Theme.space2)
        }
    }
}

// MARK: OTP

/// One of the two ways in, as a Form row that picks it: the title, what the
/// way does, and a checkmark on the chosen one.
private struct OtpBranchRow: View {
    let title: String
    let hint: String
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: Theme.space6) {
                VStack(alignment: .leading, spacing: Theme.space1) {
                    Text(title).foregroundStyle(Theme.ink)
                    Text(hint).font(.footnote).foregroundStyle(Theme.muted)
                }
                Spacer(minLength: 0)
                Image(systemName: "checkmark")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(Theme.accent)
                    .opacity(selected ? 1 : 0)
            }
        }
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// The OTP setup, as the desktop's chooser: once saved, one line that says
/// codes fill themselves in; otherwise two ways in: the app sets OTP up at
/// school, or the setup is imported from an authenticator's export QR
/// (camera or a screenshot on this phone) or a pasted TitechApp secret.
struct OtpImportField: View {
    let saved: Bool
    let verifiedAccount: Bool
    let canShowCode: Bool
    @Binding var setup: String
    let openSetup: () -> Void
    @State private var changing = false
    @State private var branch = Branch.help
    @State private var path = Path.export
    @State private var scanning = false
    @State private var photo: PhotosPickerItem?
    @State private var choices: [OtpImportAccount] = []
    /// What was read and the setup it filled in: shown only while the field
    /// still holds that setup. An empty name is a bare secret.
    @State private var read: (setup: String, name: String)?
    @State private var error: String?
    @State private var copied = false
    @FocusState private var editing: Bool
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL

    /// The app sets OTP up at school, or an existing setup is imported.
    private enum Branch: Hashable { case help, existing }
    /// Where an imported setup comes from.
    private enum Path: Hashable { case export, paste }

    /// The chooser is open: neither a saved setup nor a good read folds it.
    private var choosing: Bool {
        if saved && !changing && setup.isEmpty { return false }
        if let read, read.setup == setup, !setup.isEmpty, !changing { return false }
        return true
    }

    var body: some View {
        Section(t("settings.main.oneTimePassword")) {
            if choosing {
                OtpBranchRow(title: t("otpEnrollment.help"), hint: t("otpEnrollment.helpHint"), selected: branch == .help) { branch = .help }
                OtpBranchRow(title: t("otpEnrollment.import"), hint: t("otpEnrollment.importHint"), selected: branch == .existing) { branch = .existing }
            } else {
                status
            }
        }
        if choosing {
            Section {
                switch branch {
                // Asked once, before the school page opens, whatever the
                // school has: Core then replaces an existing setup.
                case .help:
                    Button(t("otpEnrollment.start")) {
                        model.notices.confirm(title: t("otpEnrollment.help"), message: t("otpEnrollment.confirm"),
                                              action: t("otpEnrollment.start"), destructive: true, run: openSetup)
                    }
                case .existing: importing
                }
                leaveChange
            }
        }
    }

    @ViewBuilder
    private var status: some View {
        if saved && !changing && setup.isEmpty {
            HStack {
                Label(t(verifiedAccount ? "settings.credentialImport.codesAreFilledInFor" : "otpEnrollment.savedOnDevice"), systemImage: "checkmark.circle.fill")
                    .labelStyle(.titleAndIcon)
                    .foregroundStyle(Theme.ok, Theme.ink)
                Spacer()
                Button(t("settings.credentialImport.change")) { changing = true }
            }
            if canShowCode {
                SchoolOtpCodeRow()
            }
            // A QR on this screen cannot be scanned by this phone, so the
            // `otpauth://` link goes straight to the installed authenticator.
            if verifiedAccount && canShowCode {
                SourceTiles {
                    Button(t("settings.credentialImport.addToAuthenticator"), systemImage: "key.viewfinder") { Task { await addToAuthenticator() } }
                    Button(t(copied ? "settings.credentialImport.copied" : "settings.credentialImport.copySetup"), systemImage: "doc.on.doc") { Task { await copySetup() } }
                }
            }
            Text(t(verifiedAccount ? "settings.credentialImport.ifYouResetOTPAt" : "otpEnrollment.connectBeforeExport"))
                .font(.footnote)
                .foregroundStyle(Theme.muted)
            if let error {
                Text(error).font(.footnote).foregroundStyle(Theme.danger)
            }
        } else if let read, read.setup == setup, !setup.isEmpty, !changing {
            // A good read folds the chooser into one line, like a saved
            // setup; Change opens it again to fix a wrong image or link.
            HStack {
                Label(readText(read.name), systemImage: "checkmark.circle.fill")
                    .labelStyle(.titleAndIcon)
                    .foregroundStyle(Theme.ok, Theme.ink)
                Spacer()
                Button(t("settings.credentialImport.change")) { changing = true }
            }
        }
    }

    private func readText(_ name: String) -> String {
        t("settings.credentialImport.readAccountReadyOnceConnected", ["account": name.isEmpty ? t("settings.credentialImport.otpSecret") : name])
    }

    /// The camera, photo and account pickers, attached to one row only: in a
    /// Form every view is its own row, and a sheet on each would compete.
    private func presenters<V: View>(_ row: V) -> some View {
        row
            .appNoticeFlow(scanning || !choices.isEmpty)
            .sheet(isPresented: $scanning) {
                QRScanner { payload in
                    scanning = false
                    load(payload)
                }
                .ignoresSafeArea()
            }
            .onChange(of: photo) { _, item in
                guard let item else { return }
                photo = nil
                Task { await readPhoto(item) }
            }
            .confirmationDialog(t("settings.credentialImport.whichAccountShouldBeUsed"), isPresented: Binding(
                get: { !choices.isEmpty },
                // A tap outside (an iPad popover) dismisses as Cancel does.
                set: { if !$0 { choices = [] } }
            ), titleVisibility: .visible) {
                ForEach(Array(choices.enumerated()), id: \.offset) { _, account in
                    Button(Self.name(account)) { choose(account) }
                }
                Button(t("common.cancel"), role: .cancel) { choices = [] }
            }
    }

    @ViewBuilder
    private var importing: some View {
        presenters(
            Picker(t("settings.credentialImport.source"), selection: $path) {
                Text(t("settings.credentialImport.sourceAuthenticator")).tag(Path.export)
                Text(t("settings.credentialImport.sourceTitechApp")).tag(Path.paste)
            }
            .pickerStyle(.segmented)
        )
        switch path {
        case .export:
            SourceTiles {
                if DataScannerViewController.isSupported {
                    Button(t("settings.credentialImport.scanQR"), systemImage: "qrcode.viewfinder") { scanning = true }
                }
                PhotosPicker(selection: $photo, matching: .images) {
                    Label(t("settings.credentialImport.fromPhoto"), systemImage: "photo")
                }
            }
            Text(t("settings.credentialImport.exportFromGoogleAuthenticator"))
                .font(.footnote)
                .foregroundStyle(Theme.muted)
            OtpGuideButton(guide: .google)
        case .paste:
            TextField(t("settings.credentialImport.otpauthOrSecretKey"), text: $setup)
                .textContentType(nil)
                .keyboardType(.asciiCapable)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .privacySensitive()
                .focused($editing)
                // A finished entry is read at once, like a paste; saving is
                // only for whether the school accepts it.
                .onSubmit { checkTyped() }
                .onChange(of: editing) { _, now in if !now { checkTyped() } }
                .onChange(of: setup) { _, _ in error = nil }
            SourceTiles {
                Button(t("settings.credentialImport.paste"), systemImage: "doc.on.clipboard") {
                    if let text = UIPasteboard.general.string { load(text, pasted: true) } else { error = t("settings.credentialImport.theClipboardIsEmpty") }
                }
            }
            Text(t("settings.credentialImport.pasteFromTitechApp"))
                .font(.footnote)
                .foregroundStyle(Theme.muted)
            OtpGuideButton(guide: .titechApp)
        }
        Text(t("settings.credentialImport.readOnThisDevice"))
            .font(.footnote)
            .foregroundStyle(Theme.muted)
        if let read, read.setup == setup {
            Text(readText(read.name))
                .font(.footnote)
                .foregroundStyle(Theme.ok)
        }
        if let error {
            Text(error).font(.footnote).foregroundStyle(Theme.danger)
        }
    }

    /// Opened with Change: fold back to the setup just read, or drop a wrong
    /// entry and keep the saved one.
    @ViewBuilder
    private var leaveChange: some View {
        if changing, let read, read.setup == setup, !setup.isEmpty {
            Button(t("settings.credentialImport.collapse")) { changing = false }
        }
        if saved {
            Button(t("settings.credentialImport.keepTheSavedSetup")) {
                setup = ""
                read = nil
                error = nil
                changing = false
            }
        }
    }

    /// `pasted` text is a setup link or secret, not a QR code, so a payload
    /// Core cannot read is worded for what the person gave.
    private func load(_ payload: String, pasted: Bool = false, fold: Bool = true) {
        error = nil
        do {
            let accounts = try importOtp(payload: payload)
            if accounts.count == 1 { choose(accounts[0], fold: fold) } else { choices = accounts }
        } catch OtpImportError.MultiplePages {
            error = t("error.otp-import-multiple")
        } catch OtpImportError.Unsupported {
            error = t("error.otp-import-unsupported")
        } catch {
            self.error = t(pasted ? "settings.credentialImport.notASetupLinkOrSecret" : "error.otp-import-invalid")
        }
    }

    private func checkTyped() {
        guard !setup.isEmpty, read?.setup != setup, error == nil else { return }
        load(setup, pasted: true, fold: false)
    }

    private func readPhoto(_ item: PhotosPickerItem) async {
        guard let data = try? await item.loadTransferable(type: Data.self),
            let image = UIImage(data: data)?.cgImage
        else {
            error = t("settings.credentialImport.couldNotLoadTheImage")
            return
        }
        guard let payload = await Self.qrPayload(in: image) else {
            error = t("settings.credentialImport.noQRCodeFoundChoose")
            return
        }
        load(payload)
    }

    private func addToAuthenticator() async {
        error = nil
        do {
            let link = try await model.readSavedSecret(.otpLink)
            guard let url = URL(string: link) else { return }
            openURL(url) { accepted in
                if !accepted { error = t("settings.credentialImport.noAuthenticatorAppOnThis") }
            }
        } catch SdkError.Cancelled {
            // The person closed the system's prompt.
        } catch {
            self.error = AppModel.describe(error)
        }
    }

    /// The link is the second factor itself, so it is read and copied like a
    /// password.
    private func copySetup() async {
        error = nil
        do {
            copySecret(try await model.readSavedSecret(.otpLink))
            copied = true
            try? await Task.sleep(for: .seconds(2))
            copied = false
        } catch SdkError.Cancelled {
            // The person closed the system's prompt.
        } catch {
            self.error = AppModel.describe(error)
        }
    }

    /// A good read from a scan, a photo or a paste folds the chooser into one
    /// line. A typed entry read as the field loses focus stays open: that is
    /// often the tap on Save and Connect, which must not move under the finger.
    private func choose(_ account: OtpImportAccount, fold: Bool = true) {
        setup = account.setup
        choices = []
        read = (account.setup, Self.name(account))
        // What was read shows in the paste field when Change opens it again.
        branch = .existing
        path = .paste
        changing = !fold
    }

    private static func name(_ account: OtpImportAccount) -> String {
        [account.issuer, account.label].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    /// The first QR code Vision finds in a still image.
    nonisolated static func qrPayload(in image: CGImage) async -> String? {
        await Task.detached {
            let request = VNDetectBarcodesRequest()
            request.symbologies = [.qr]
            try? VNImageRequestHandler(cgImage: image).perform([request])
            return request.results?.compactMap(\.payloadStringValue).first
        }.value
    }
}

/// VisionKit's live QR scanner; reports the first code it recognizes.
private struct QRScanner: UIViewControllerRepresentable {
    let found: (String) -> Void

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])], qualityLevel: .balanced,
            isHighlightingEnabled: true)
        scanner.delegate = context.coordinator
        try? scanner.startScanning()
        return scanner
    }

    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(found: found) }

    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let found: (String) -> Void
        private var done = false
        init(found: @escaping (String) -> Void) { self.found = found }

        func dataScanner(
            _ scanner: DataScannerViewController, didAdd items: [RecognizedItem], allItems: [RecognizedItem]
        ) {
            guard !done else { return }
            for case let .barcode(code) in items {
                if let payload = code.payloadStringValue {
                    done = true
                    scanner.stopScanning()
                    found(payload)
                    return
                }
            }
        }
    }
}

// MARK: Matrix

/// The Matrix card: scan it live, or give Core one image (a photo taken with
/// the system camera, one from the library, or one on the clipboard); Core
/// reads the 70 cells and the person checks the grid against the card before
/// saving. Pasting all 70 letters (copied from the desktop app) fills the grid
/// too.
struct MatrixImportSection: View {
    /// The saved card, when there is one.
    let saved: SavedSecretAccess?
    @Binding var matrix: String
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @State private var cells = Array(repeating: "", count: 70)
    @State private var confidence: [MatrixConfidence?] = Array(repeating: nil, count: 70)
    @State private var editing = false
    @State private var camera: LiveScan?
    @State private var photo: PhotosPickerItem?
    @State private var choosingImage = false
    @State private var pickingPhoto = false
    @State private var takingPhoto = false
    @State private var reading = false
    @State private var note: String?
    @State private var error: String?

    var body: some View {
        Section {
            if !editing {
                HStack(spacing: Theme.space6) {
                    Text(saved != nil ? t("settings.credentialImport.saved") : t("settings.studyProfile.notSet"))
                        .foregroundStyle(saved != nil ? Theme.ok : Theme.muted)
                    if let saved {
                        Spacer(minLength: 0)
                        RevealButton(shown: saved.value != nil) {
                            if saved.value == nil { saved.show(model) } else { saved.hide() }
                        }
                        SecretCopyButton(copied: saved.copied) { saved.copy(model) }
                    }
                }
                .disabled(saved?.busy == true)
            }
            SourceTiles {
                if model.canScanMatrix {
                    if UIImagePickerController.isSourceTypeAvailable(.camera) {
                        Button(t("settings.credentialImport.autoScan"), systemImage: "camera.viewfinder") { startCamera() }
                    }
                    Button(t("settings.credentialImport.uploadImage"), systemImage: "photo.on.rectangle") { choosingImage = true }
                }
                Button(t("settings.credentialImport.paste"), systemImage: "doc.on.clipboard") { pasteClipboard() }
                if !editing {
                    Button(t("settings.credentialImport.enterManually"), systemImage: "keyboard") { editing = true }
                }
            }
            .disabled(reading)
            .appNoticeFlow(choosingImage || pickingPhoto || takingPhoto)
            // Presentation lives on one row: modifiers on a Section repeat on
            // every row, and several covers presenting at once tear down the
            // settings sheet.
            .confirmationDialog(t("settings.credentialImport.uploadImage"), isPresented: $choosingImage) {
                if UIImagePickerController.isSourceTypeAvailable(.camera) {
                    Button(t("settings.credentialImport.takePhoto")) { takingPhoto = true }
                }
                Button(t("settings.credentialImport.chooseFromLibrary")) { pickingPhoto = true }
            }
            .photosPicker(isPresented: $pickingPhoto, selection: $photo, matching: .images)
            .fullScreenCover(isPresented: $takingPhoto) {
                SystemCamera { image in
                    takingPhoto = false
                    if let image { Task { await scan(image) } }
                }
                .ignoresSafeArea()
            }
            .onChange(of: photo) { _, item in
                guard let item else { return }
                photo = nil
                Task {
                    guard let data = try? await item.loadTransferable(type: Data.self) else {
                        error = t("settings.credentialImport.couldNotLoadTheImage")
                        return
                    }
                    await scan(data)
                }
            }
            .onChange(of: cells) { _, value in
                // Core checks for all 70 letters when the account is saved.
                matrix = value.joined()
            }
            .fullScreenCover(item: $camera) { live in
                MatrixCameraScreen(session: live.session) { result in
                    camera = nil
                    if let result { apply(result) }
                }
            }
            if reading {
                ProgressView(value: Double(model.ocrProgress), total: 70) {
                    Text(t("settings.credentialImport.readingDone70", ["done": model.ocrProgress])).font(.footnote)
                }
            }
            if editing || savedCells != nil {
                MatrixGrid(cells: grid, confidence: $confidence)
                if editing { legend }
            }
            if let note { Text(note).font(.footnote).foregroundStyle(Theme.muted) }
            if let error { Text(error).font(.footnote).foregroundStyle(Theme.danger) }
        } header: {
            Text(t("settings.main.matrixCard"))
        } footer: {
            Text(model.canScanMatrix
                ? t("settings.credentialImport.layTheCardFlatAnd")
                : t("settings.credentialImport.readingIsNotAvailableOn"))
        }
    }

    /// The saved card's letters while they are shown.
    private var savedCells: [String]? {
        guard !editing, scenePhase == .active, let text = saved?.value else { return nil }
        return text.filter { !$0.isWhitespace }.map(String.init)
    }

    /// The card being entered, or the saved one on show: its first changed
    /// letter makes it a new card to save.
    private var grid: Binding<[String]> {
        Binding {
            savedCells ?? cells
        } set: { next in
            cells = next
            editing = true
            saved?.hide()
        }
    }

    private var legend: some View {
        HStack(spacing: Theme.space6) {
            swatch(Theme.okSoft, t("settings.credentialImport.certain"))
            swatch(Theme.warnSoft, t("settings.credentialImport.check"))
            swatch(Theme.dangerSoft, t("settings.credentialImport.unreadable"))
        }
        .font(.caption)
        .foregroundStyle(Theme.muted)
    }

    private func swatch(_ color: Color, _ text: String) -> some View {
        HStack(spacing: Theme.space2) {
            RoundedRectangle(cornerRadius: Theme.radiusCourseMarker, style: .continuous).fill(color).frame(width: 12, height: 12)
            Text(text)
        }
    }

    private func scan(_ data: Data) async {
        guard let image = UIImage(data: data) else {
            error = t("settings.credentialImport.couldNotLoadTheImage")
            return
        }
        await scan(image)
    }

    private func scan(_ image: UIImage) async {
        // OCR reads PNG/JPEG/WebP; HEIC photos are converted here, drawn
        // upright so a camera still's orientation flag does not matter.
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let upright = UIGraphicsImageRenderer(size: image.size, format: format).image { _ in
            image.draw(in: CGRect(origin: .zero, size: image.size))
        }
        guard let jpeg = upright.jpegData(compressionQuality: 0.95) else {
            error = t("settings.credentialImport.couldNotLoadTheImage")
            return
        }
        await scan(jpeg: jpeg)
    }

    /// An image on the clipboard is read like a photo; otherwise its text
    /// must be the 70 letters.
    private func pasteClipboard() {
        let board = UIPasteboard.general
        if model.canScanMatrix, board.hasImages, let image = board.image {
            Task { await scan(image) }
        } else if let text = board.string {
            paste(text)
        } else {
            error = t("settings.credentialImport.theClipboardHasNoImage")
        }
    }

    private func startCamera() {
        error = nil
        note = nil
        do { camera = LiveScan(session: try model.beginMatrixCamera()) } catch {
            self.error = AppModel.describe(error)
        }
    }

    /// The final state of a live scan fills the same draft as a photo.
    private func apply(_ result: [MatrixCell]) {
        guard result.count == 70 else { return }
        cells = result.map(\.text)
        confidence = result.map(\.level)
        editing = true
        note = t("settings.credentialImport.checkTheColouredCellsAgainst")
    }

    private func scan(jpeg: Data) async {
        reading = true
        error = nil
        note = nil
        defer { reading = false }
        do {
            let result = try await model.scanMatrix(jpeg)
            guard result.count == 70 else {
                error = t("settings.credentialImport.couldNotFindTheGrid")
                return
            }
            cells = result.map(\.text)
            confidence = result.map(\.level)
            editing = true
            note = t("settings.credentialImport.checkTheColouredCellsAgainst")
        } catch {
            self.error = AppModel.describe(error)
        }
    }

    /// Core reads letters along rows, or titech-app's export (down columns).
    private func paste(_ text: String) {
        guard let pasted = try? parseMatrixText(text: text) else {
            error = t("settings.credentialImport.pasteExactly70LettersIn")
            return
        }
        error = nil
        cells = pasted.cells.map(String.init)
        confidence = Array(repeating: nil, count: 70)
        note = pasted.order == .columns ? t("settings.credentialImport.matrixImportedFromTitechApp") : nil
        editing = true
    }
}

/// 7 rows × 10 columns (A–J), one letter each, tinted by Core's review level.
/// A letter moves on to the next cell; Delete in an empty cell goes back to
/// the one before. Each cell is 44 pt tall and its whole tile takes the tap;
/// ten columns leave it narrower than that on a phone.
private struct MatrixGrid: View {
    @Binding var cells: [String]
    @Binding var confidence: [MatrixConfidence?]
    @State private var focus: Int?

    var body: some View {
        Grid(horizontalSpacing: 3, verticalSpacing: 3) {
            GridRow {
                Text("")
                ForEach(0..<10, id: \.self) { column in
                    Text(String(UnicodeScalar(65 + column)!)).font(.caption2.weight(.semibold)).foregroundStyle(Theme.muted)
                }
            }
            ForEach(0..<7, id: \.self) { row in
                GridRow {
                    Text("\(row + 1)").font(.caption2.weight(.semibold)).foregroundStyle(Theme.muted)
                    ForEach(0..<10, id: \.self) { column in cell(row * 10 + column) }
                }
            }
        }
        .padding(.vertical, Theme.space2)
    }

    private func cell(_ index: Int) -> some View {
        MatrixLetterField(
            letter: cells[index],
            focused: focus == index,
            began: { focus = index },
            ended: { if focus == index { focus = nil } },
            typed: { letter in
                cells[index] = letter
                // A corrected cell is the person's own entry now.
                confidence[index] = nil
                if !letter.isEmpty, index < 69 { focus = index + 1 }
            },
            backFromEmpty: { if index > 0 { focus = index - 1 } }
        )
        .privacySensitive()
        .frame(minWidth: 24, maxWidth: .infinity, minHeight: 44)
        .background(fill(index), in: RoundedRectangle(cornerRadius: Theme.radiusChip, style: .continuous))
    }

    private func fill(_ index: Int) -> Color {
        switch confidence[index] {
        case nil: return Theme.surface2
        case .high: return Theme.okSoft
        case .medium: return Theme.warnSoft
        case .low: return Theme.dangerSoft
        }
    }
}

/// One Matrix cell's field. UIKit rather than SwiftUI's `TextField`, which
/// reports nothing when Delete is pressed in an empty field, so the grid
/// could not step back.
private struct MatrixLetterField: UIViewRepresentable {
    let letter: String
    let focused: Bool
    let began: () -> Void
    let ended: () -> Void
    /// The one letter now in the cell, or "" once it is deleted.
    let typed: (String) -> Void
    let backFromEmpty: () -> Void

    func makeUIView(context: Context) -> Field {
        let field = Field()
        field.delegate = context.coordinator
        field.textAlignment = .center
        let baseSize = UIFontDescriptor
            .preferredFontDescriptor(
                withTextStyle: .callout,
                compatibleWith: UITraitCollection(preferredContentSizeCategory: .large))
            .pointSize
        field.font = UIFontMetrics(forTextStyle: .callout)
            .scaledFont(for: .monospacedSystemFont(ofSize: baseSize, weight: .semibold))
        field.adjustsFontForContentSizeCategory = true
        field.textColor = UIColor(Theme.ink)
        field.tintColor = UIColor(Theme.accent)
        field.keyboardType = .asciiCapable
        field.autocapitalizationType = .allCharacters
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.smartInsertDeleteType = .no
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return field
    }

    func updateUIView(_ field: Field, context: Context) {
        context.coordinator.parent = self
        if field.text != letter { field.text = letter }
        field.backFromEmpty = backFromEmpty
        if focused, !field.isFirstResponder {
            // Not during the view update that moved the focus.
            DispatchQueue.main.async { field.becomeFirstResponder() }
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    final class Field: UITextField {
        var backFromEmpty: (() -> Void)?

        override func deleteBackward() {
            if text?.isEmpty ?? true { backFromEmpty?() } else { super.deleteBackward() }
        }
    }

    final class Coordinator: NSObject, UITextFieldDelegate {
        var parent: MatrixLetterField

        init(parent: MatrixLetterField) { self.parent = parent }

        func textFieldDidBeginEditing(_ field: UITextField) { parent.began() }
        func textFieldDidEndEditing(_ field: UITextField) { parent.ended() }

        /// A typed or pasted letter replaces the cell's; Delete empties it.
        func textField(_ field: UITextField, shouldChangeCharactersIn range: NSRange, replacementString string: String) -> Bool {
            let letter = String(string.uppercased().filter { $0.isASCII && $0.isLetter }.suffix(1))
            if string.isEmpty {
                parent.typed("")
            } else if !letter.isEmpty {
                parent.typed(letter)
            }
            return false
        }
    }
}

/// One live camera session, presented while it runs.
private struct LiveScan: Identifiable {
    let id = UUID()
    let session: MatrixCameraSession
}
