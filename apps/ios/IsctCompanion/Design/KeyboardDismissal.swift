import SwiftUI

extension View {
    /// Scrolling needs nothing here: a list or scroll view already dismisses
    /// the keyboard by default.
    func tapDismissesKeyboard() -> some View {
        gesture(KeyboardDismissTap())
    }
}

/// UIKit's tap, because SwiftUI's `onTapGesture` takes the tap from a Form's
/// rows and buttons.
private struct KeyboardDismissTap: UIGestureRecognizerRepresentable {
    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    func makeUIGestureRecognizer(context: Context) -> UITapGestureRecognizer {
        let tap = UITapGestureRecognizer()
        tap.cancelsTouchesInView = false
        tap.delegate = context.coordinator
        return tap
    }

    func handleUIGestureRecognizerAction(_ tap: UITapGestureRecognizer, context: Context) {
        // After the tapped button has acted, so the page does not move under
        // the finger first.
        DispatchQueue.main.async {
            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        }
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        /// The edited field's own row counts as inside: its eye or clear
        /// button keeps the keyboard.
        func gestureRecognizer(_: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            for view in sequence(first: touch.view, next: { $0?.superview }) {
                if view is UITextInput { return false }
                if let row = view as? UICollectionViewCell { return !row.holdsFirstResponder }
            }
            return true
        }

        func gestureRecognizer(
            _: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith _: UIGestureRecognizer
        ) -> Bool { true }
    }
}

private extension UIView {
    var holdsFirstResponder: Bool { isFirstResponder || subviews.contains { $0.holdsFirstResponder } }
}
