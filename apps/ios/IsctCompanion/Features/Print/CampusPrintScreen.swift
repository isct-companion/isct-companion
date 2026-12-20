import IsctCore
import PDFKit
import SwiftUI

/// The app's own print screen, the same one Android has: the campus printer
/// for a PDF or a picture, from the share sheet's "Print via campus printer"
/// or a reader's print button. The person picks pages from the thumbnails
/// or by number, copies, sides and colour (and, for a picture, its page);
/// Core checks the account and the printer as the screen opens, keeps only
/// the chosen pages, bills the student ID and sends. The send outlives the
/// screen (`CampusPrintRun`).
struct CampusPrintScreen: View {
    let request: CampusPrintRequest
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var submittedID: UInt64?
    @State private var loaded: Loaded = .loading
    private var run: CampusPrintRun { .shared }

    enum Loaded {
        case loading
        case ready(PrintDocument)
        case unsupported
    }

    var body: some View {
        NavigationStack {
            content
                .background(Theme.bg)
                .navigationTitle(t("campusPrint.window.printToCampusPrinter"))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(t("common.close")) {
                            dismiss()
                        }
                    }
                }
        }
        .onAppear { run.refresh(model) }
        .task {
            let document = await Task.detached { [request] in PrintDocument.load(request) }.value
            loaded = document.map(Loaded.ready) ?? .unsupported
        }
    }

    @ViewBuilder
    private var content: some View {
        switch run.state {
        case let .sending(title):
            SendingView(title: title) { dismiss() }
        case let .ended(id, title, report):
            EndedView(title: title, printed: report.printed, message: CampusPrintRun.text(report.message), done: {
                run.acknowledge(model, id: id)
                if id == submittedID { dismiss() }
            }, again: id == submittedID ? { run.acknowledge(model, id: id) } : nil)
        case .idle:
            // Without Core's printer settings there is nothing to offer.
            if let capabilities = try? campusPrinterCapabilities() {
                switch loaded {
                case .loading:
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                case .unsupported:
                    ContentUnavailableView {
                        Label(request.name, systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(t("campusPrint.screen.otherFiles"))
                    }
                case let .ready(document):
                    PrintSettings(document: document, capabilities: capabilities, submittedID: $submittedID)
                }
            } else {
                ContentUnavailableView {
                    Label(t("campusPrint.window.printToCampusPrinter"), systemImage: "exclamationmark.triangle")
                } description: {
                    Text(t("campusPrint.screen.checkFailed"))
                }
            }
        }
    }
}

private struct PrintSettings: View {
    let document: PrintDocument
    @Environment(AppModel.self) private var model
    @State private var copies = 1
    @State private var sides: CampusPrintSides
    @State private var color: CampusPrintColor
    @State private var media: CampusPrintMedia
    @State private var flipPaper = false
    @State private var turns = 0
    @State private var choosing = false
    @State private var pagesText = ""
    @State private var checkRound = 0
    @State private var check: CampusPrinterState?
    let capabilities: CampusPrinterCapabilities

    @Binding var submittedID: UInt64?

    init(document: PrintDocument, capabilities: CampusPrinterCapabilities, submittedID: Binding<UInt64?>) {
        _submittedID = submittedID
        self.document = document
        self.capabilities = capabilities
        _sides = State(initialValue: capabilities.defaultSides)
        _color = State(initialValue: capabilities.defaultColor)
        _media = State(initialValue: capabilities.media[0])
    }

    private var total: Int { document.pages }
    private var canChoose: Bool { document.isPDF && total > 1 }
    private func selection(toggling page: UInt32? = nil) -> CampusPrintSelection? {
        try? campusPrintSelection(total: UInt32(total), text: choosing && canChoose ? pagesText : nil, toggle: page, sides: sides)
    }
    private var pagesBad: Bool { selection()?.pages == nil }
    private var maxCopies: Int { Int(capabilities.maxCopies) }
    private var layout: CampusPrintImageLayout? {
        guard case let .image(image) = document.kind else { return nil }
        return try? campusPrintImageLayout(media: media, width: image.size.width, height: image.size.height,
                                           quarterTurns: UInt8(turns % 4), flipPaper: flipPaper)
    }

    var body: some View {
        Form {
            Section { status }
            Section {
                Label {
                    VStack(alignment: .leading, spacing: Theme.space1) {
                        Text(document.name).font(.headline).lineLimit(1)
                        if canChoose {
                            Text(t("campusPrint.screen.allPages", ["count": total]))
                                .font(.subheadline).foregroundStyle(Theme.muted)
                        }
                    }
                } icon: {
                    Image(systemName: document.isPDF ? "doc.richtext" : "photo")
                        .foregroundStyle(Theme.accent)
                }
                if case let .image(image) = document.kind, let layout {
                    ImagePage(image: image, layout: layout, turns: turns) {
                        turns += 1
                    }
                } else if case let .pdf(pdf?) = document.kind {
                    pageStrip(pdf)
                }
            }
            Section {
                Stepper(value: $copies, in: 1...max(maxCopies, 1)) {
                    LabeledContent(t("campusPrint.window.copies"), value: "\(copies)")
                }
                if canChoose { pagesRow }
                if let layout {
                    let orientation = Binding(get: { layout.pageWidth > layout.pageHeight }, set: { landscape in
                        if landscape != (layout.pageWidth > layout.pageHeight) { flipPaper.toggle() }
                    })
                    option(t("campusPrint.screen.orientation"), orientation, [
                        (false, t("campusPrint.screen.portrait")), (true, t("campusPrint.screen.landscape")),
                    ])
                }
                option(t("campusPrint.window.sides"), $sides, [
                    (.oneSided, t("campusPrint.window.oneSided")),
                    (.longEdge, t("campusPrint.window.longEdge")),
                    (.shortEdge, t("campusPrint.window.shortEdge")),
                ])
                option(t("campusPrint.window.color"), $color, [
                    (.mono, t("campusPrint.window.blackAndWhite")), (.color, t("campusPrint.window.inColor")),
                ])
                // A PDF prints on the paper its pages are made for; only a
                // picture is laid out on the paper chosen here.
                if !document.isPDF {
                    option(t("campusPrint.screen.paper"), $media, capabilities.media.map {
                        ($0, $0 == .a4 ? "A4" : "Letter")
                    })
                }
            } footer: {
                Text(t("campusPrint.screen.rules"))
            }
        }
        .scrollContentBackground(.hidden)
        .safeAreaInset(edge: .bottom) { bottomBar }
        .task(id: checkRound) {
            check = nil
            check = await model.campusPrinterState() ?? .problem(
                message: CampusPrintMessage(key: "campusPrint.screen.checkFailed", args: [:]))
        }
    }

    @ViewBuilder
    private var status: some View {
        switch check {
        case nil:
            HStack(spacing: Theme.space4) {
                ProgressView()
                Text(t("campusPrint.screen.checking")).foregroundStyle(Theme.muted)
            }
        case let .ready(studentId):
            Label {
                Text(t("tools.campusPrinter.readyToPrint") + " · " + t("tools.campusPrinter.billedTo", ["id": studentId]))
                    .fontWeight(.semibold)
            } icon: {
                Image(systemName: "checkmark.circle.fill")
            }
            .foregroundStyle(Theme.ok)
        case let .problem(message):
            VStack(alignment: .leading, spacing: Theme.space5) {
                Label(CampusPrintRun.text(message), systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(Theme.warn)
                Button(t("tools.checkAgain"), systemImage: "arrow.clockwise") { checkRound += 1 }
                    .buttonStyle(.bordered)
            }
            .padding(.vertical, Theme.space2)
        }
    }

    private var pagesRow: some View {
        VStack(alignment: .leading, spacing: Theme.space5) {
            Text(t("campusPrint.screen.pages"))
            Picker(t("campusPrint.screen.pages"), selection: $choosing) {
                Text(t("campusPrint.screen.allPages", ["count": total])).tag(false)
                Text(t("campusPrint.screen.choosePages")).tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            if choosing {
                TextField(t("campusPrint.screen.pagesExample"), text: $pagesText)
                    .keyboardType(.numbersAndPunctuation)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel(t("campusPrint.screen.pagesField"))
                if pagesBad {
                    Text(pagesText.trimmingCharacters(in: .whitespaces).isEmpty
                         ? t("campusPrint.screen.pagesEmpty")
                         : t("campusPrint.screen.pagesInvalid", ["count": total]))
                        .font(.footnote)
                        .foregroundStyle(Theme.danger)
                }
            }
        }
        .padding(.vertical, Theme.space2)
    }

    private func option<Value: Hashable>(_ label: String, _ selection: Binding<Value>, _ choices: [(Value, String)]) -> some View {
        VStack(alignment: .leading, spacing: Theme.space5) {
            Text(label)
            Picker(label, selection: selection) {
                ForEach(choices.indices, id: \.self) { index in
                    Text(choices[index].1).tag(choices[index].0)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
        }
        .padding(.vertical, Theme.space2)
    }

    private func pageStrip(_ pdf: PDFDocument) -> some View {
        // Every page is marked while all of them print.
        let current = selection()
        let chosen: Set<Int> = current?.text == nil ? Set(1...max(total, 1)) : Set((current?.pages ?? []).map(Int.init))
        let all = chosen.count == total
        return VStack(alignment: .leading, spacing: Theme.space3) {
            if canChoose {
                HStack {
                    Text(chosen.isEmpty
                         ? t("campusPrint.screen.tapToChoose")
                         : t("campusPrint.screen.chosen", ["count": chosen.count]))
                        .font(.footnote)
                        .foregroundStyle(Theme.muted)
                    Spacer()
                    Button(t(all ? "campusPrint.screen.chooseNone" : "campusPrint.screen.chooseAll")) {
                        choosing = all
                        if all { pagesText = "" }
                    }
                    .font(.footnote.weight(.semibold))
                    .buttonStyle(.borderless)
                }
            }
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: Theme.space5) {
                    ForEach(1...max(total, 1), id: \.self) { number in
                        let marked = canChoose && chosen.contains(number)
                        Button { toggle(number) } label: {
                            PageThumb(pdf: pdf, index: number - 1, number: number, marked: marked)
                                .opacity(!canChoose || marked ? 1 : 0.45)
                        }
                        .buttonStyle(.plain)
                        .disabled(!canChoose)
                        .accessibilityLabel(t("campusPrint.screen.page", ["number": number]))
                        .accessibilityAddTraits(marked ? .isSelected : [])
                    }
                }
                .padding(.vertical, Theme.space4)
                .padding(.horizontal, Theme.space2)
            }
        }
    }

    /// A tap adds or removes one page; choosing every page is printing all
    /// of them.
    private func toggle(_ page: Int) {
        guard let next = selection(toggling: UInt32(page)) else { return }
        choosing = next.text != nil
        pagesText = next.text ?? ""
    }

    /// Larger than Core takes: refused here, before anything is read.
    private var tooLarge: Bool { document.isPDF && document.tooLarge(maxBytes) }
    private var maxBytes: UInt64 { capabilities.maxDocumentBytes }

    private var blocked: Bool {
        if pagesBad || tooLarge || (!document.isPDF && layout == nil) { return true }
        if case .ready = check { return false }
        return true
    }

    private var bottomBar: some View {
        VStack(spacing: Theme.space5) {
            if tooLarge {
                Text(t("campusPrint.notice.tooLarge", ["megabytes": maxBytes / (1024 * 1024)]))
                    .font(.footnote)
                    .foregroundStyle(Theme.warn)
                    .multilineTextAlignment(.center)
            } else if let selected = selection(), selected.pages != nil, total > 0 {
                Text(t("campusPrint.screen.summary", ["pages": selected.count, "sheets": selected.sheets, "copies": copies]))
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)
            }
            Button(action: send) {
                Label(t("campusPrint.window.print"), systemImage: "printer")
                    .font(.headline)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, Theme.space3)
            }
            .buttonStyle(.borderedProminent)
            .disabled(blocked)
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.top, Theme.space5)
        .padding(.bottom, Theme.space3)
        .background(.bar)
    }

    private func send() {
        guard let pages = selection()?.pages else { return }
        let job = CampusPrintJob(
            title: document.name, copies: UInt32(copies), sides: sides, color: color, pages: pages)
        let (file, placed, rotation, limit) = (document, layout, turns % 4, maxBytes)
        if let id = CampusPrintRun.shared.start(model, job: job, document: {
            try file.bytes(placed, turns: rotation, limit: limit)
        }) {
            submittedID = id
        }
    }
}

/// One page of a PDF, drawn small.
private struct PageThumb: View {
    let pdf: PDFDocument
    let index: Int
    let number: Int
    let marked: Bool
    @State private var picture: UIImage?

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space2) {
            ZStack(alignment: .topTrailing) {
                RoundedRectangle(cornerRadius: Theme.radiusBlock, style: .continuous)
                    .fill(.white)
                    .overlay {
                        if let picture {
                            Image(uiImage: picture).resizable().scaledToFit().padding(Theme.space1)
                        }
                    }
                    .overlay {
                        RoundedRectangle(cornerRadius: Theme.radiusBlock, style: .continuous)
                            .strokeBorder(marked ? Theme.accent : Theme.line, lineWidth: marked ? 2 : 1)
                    }
                    .frame(width: 52, height: 72)
                    // The page sits low and left in a frame a badge's half
                    // larger, so the check mark on its corner is drawn whole.
                    .padding(.top, 9)
                    .padding(.trailing, 9)
                if marked {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.headline)
                        .foregroundStyle(Theme.accentInk, Theme.accent)
                }
            }
            Text("\(number)")
                .font(.caption2.weight(marked ? .bold : .regular))
                .foregroundStyle(marked ? Theme.accent : Theme.muted)
                .frame(width: 52)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .task(id: index) {
            picture = pdf.page(at: index)?.thumbnail(of: CGSize(width: 104, height: 144), for: .mediaBox)
        }
    }
}

/// A picture's page as it will print: the paper the way it lies, the
/// printer's margin, the picture fitted inside; and a button to turn it.
private struct ImagePage: View {
    let image: UIImage
    let layout: CampusPrintImageLayout
    let turns: Int
    let turn: () -> Void
    @State private var preview: UIImage?

    var body: some View {
        let page = layout.page
        let height: CGFloat = page.width > page.height ? 150 : 210
        let width = height * page.width / page.height
        let scale = height / page.height
        let rect = layout.picture
        let sideways = !turns.isMultiple(of: 2)
        HStack(spacing: Theme.space9) {
            Spacer(minLength: 0)
            RoundedRectangle(cornerRadius: Theme.radiusBlock, style: .continuous)
                .fill(.white)
                .overlay {
                    if let preview {
                        Image(uiImage: preview).resizable()
                            .frame(width: (sideways ? rect.height : rect.width) * scale,
                                   height: (sideways ? rect.width : rect.height) * scale)
                            .rotationEffect(.degrees(Double(turns) * 90))
                    }
                }
                .overlay {
                    RoundedRectangle(cornerRadius: Theme.radiusBlock, style: .continuous).strokeBorder(Theme.line)
                }
                .frame(width: width, height: height)
                .animation(.snappy, value: turns)
            Button(action: turn) {
                VStack(spacing: Theme.space2) {
                    Image(systemName: "rotate.right")
                        .font(.title3)
                        .frame(width: 44, height: 44)
                        .background(Theme.surface2, in: Circle())
                    Text(t("campusPrint.screen.rotate")).font(.caption).foregroundStyle(Theme.muted)
                }
            }
            .buttonStyle(.plain)
            Spacer(minLength: 0)
        }
        .padding(.vertical, Theme.space4)
        .task(id: ObjectIdentifier(image)) {
            preview = await Task.detached { [image] in
                let size = image.size
                let scale = min(1, 600 / max(size.width, size.height))
                let target = CGSize(width: max(1, size.width * scale), height: max(1, size.height * scale))
                return image.preparingThumbnail(of: target) ?? image
            }.value
        }
    }
}

private struct SendingView: View {
    let title: String
    let leave: () -> Void

    var body: some View {
        VStack(spacing: Theme.space9) {
            Spacer()
            ProgressView().controlSize(.large)
            Text(t("campusPrint.window.sending")).font(.title3.weight(.bold))
            Text(title).font(.subheadline).foregroundStyle(Theme.muted).lineLimit(2).multilineTextAlignment(.center)
            Text(t("campusPrint.screen.leaveNote"))
                .font(.footnote).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
            Spacer()
            Button(action: leave) {
                Text(t("campusPrint.screen.inBackground")).frame(maxWidth: .infinity).padding(.vertical, Theme.space3)
            }
            .buttonStyle(.bordered)
        }
        .frame(maxWidth: .infinity)
        .padding(Theme.gutter)
    }
}

private struct EndedView: View {
    let title: String
    let printed: Bool
    let message: String
    let done: () -> Void
    let again: (() -> Void)?

    var body: some View {
        VStack(spacing: Theme.space8) {
            Spacer()
            Image(systemName: printed ? "checkmark" : "exclamationmark.triangle")
                .font(.largeTitle.weight(.semibold))
                .foregroundStyle(printed ? Theme.ok : Theme.warn)
                .frame(width: 88, height: 88)
                .background(printed ? Theme.okSoft : Theme.warnSoft, in: Circle())
            Text(message).font(.title3.weight(.bold)).multilineTextAlignment(.center)
            Text(title).font(.subheadline).foregroundStyle(Theme.muted).lineLimit(2).multilineTextAlignment(.center)
            Spacer()
            Button(action: done) {
                Text(t("common.done")).frame(maxWidth: .infinity).padding(.vertical, Theme.space3)
            }
            .buttonStyle(.borderedProminent)
            if let again {
                Button(action: again) {
                    Text(t("campusPrint.screen.printAgain")).frame(maxWidth: .infinity).padding(.vertical, Theme.space3)
                }
                .buttonStyle(.bordered)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(Theme.gutter)
    }
}
