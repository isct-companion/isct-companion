import SwiftUI

extension View {
    /// A tap outside the field being edited puts the keyboard away. A scroll
    /// already does: that is the system's default for a list or scroll view.
    func tapDismissesKeyboard() -> some View {
        gesture(KeyboardDismissTap())
    }
}

/// UIKit's tap rather than SwiftUI's `onTapGesture`: that one takes the tap
/// from a Form's rows and buttons, and cannot tell that it landed in a field.
/// This one only watches, so whatever was tapped still acts.
private struct KeyboardDismissTap: UIGestureRecognizerRepresentable {
    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    func makeUIGestureRecognizer(context: Context) -> UITapGestureRecognizer {
        let tap = UITapGestureRecognizer()
        tap.cancelsTouchesInView = false
        tap.delegate = context.coordinator
        return tap
    }

    func handleUIGestureRecognizerAction(_ tap: UITapGestureRecognizer, context: Context) {
        // After the tapped button has acted: it sees the field as it was, and
        // the page does not move under the finger first.
        DispatchQueue.main.async {
            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        }
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        /// Outside is neither a text field, which takes the keyboard over, nor
        /// the edited field's own row, where its eye or clear button sits.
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
