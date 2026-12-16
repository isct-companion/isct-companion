import IsctCore
import SwiftUI

/// Credential-free Core progress and intents, above the visible school page.
struct OtpEnrollmentNotice: View {
    let otp: SchoolOtpEnrollment
    @Environment(AppModel.self) private var model
    @Environment(WebRouter.self) private var web
    @Environment(Navigator.self) private var navigator

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.rowGap) {
            Text(t(message, ["account": otp.owner ?? ""]))
                .font(.subheadline)
            ViewThatFits(in: .horizontal) {
                HStack { actions }
                VStack(alignment: .leading) { actions }
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Theme.rowX)
        .padding(.vertical, Theme.rowY)
        // Nothing is left to do on the school's page, and the next step,
        // adding the code to another app, is in 設定. The old code no longer
        // works, so the person is told in a dialog that stays.
        .onChange(of: otp.stage, initial: true) { _, stage in
            guard stage == .complete else { return }
            model.notices.inform(title: t("otpEnrollment.completeTitle"), message: t(message), closeLabel: t("common.done"))
            web.otpIntent(otp, .stop)
            navigator.push(SettingsRoute.account(.science))
        }
    }

    @ViewBuilder private var actions: some View {
        if otp.stage == .saveFailed {
            Button(t("otpEnrollment.retrySave")) { web.otpIntent(otp, .retrySave) }
        }
        if otp.stage != .saving {
            Button(t(stopLabel)) { web.otpIntent(otp, .stop) }
        }
    }

    private var stopLabel: String {
        switch otp.stage {
        case .signIn, .checking, .settingUp: "common.cancel"
        default: "common.done"
        }
    }

    private var message: String {
        switch otp.stage {
        case .signIn: "otpEnrollment.signIn"
        case .checking: "otpEnrollment.checking"
        case .settingUp: "otpEnrollment.settingUp"
        case .saving: "otpEnrollment.saving"
        case .complete: "otpEnrollment.complete"
        case .accountMismatch: "otpEnrollment.accountMismatch"
        case .incomplete: "otpEnrollment.incomplete"
        case .unknown: "otpEnrollment.unknown"
        case .saveFailed: "otpEnrollment.saveFailed"
        }
    }
}
