import NumlexCore
import SwiftUI

/// The answer appearance motion: when a row's appearance pass starts, the
/// answer fades in while rising `AnswerAppearance.rise` points into place,
/// over `AnswerAppearance.duration` on the pass's cubic ease-out. SwiftUI
/// interpolates it on every display frame, so it stays smooth however
/// busy the sheet is. Drawn opacity and offset only. Reduce Motion never
/// starts a pass, so the row simply appears.
struct AnswerAppearanceMotion: ViewModifier {
    let appearing: Bool
    @State private var opacity: Double = 1
    @State private var rise: Double = 0

    func body(content: Content) -> some View {
        content
            .opacity(opacity)
            .offset(y: rise)
            .onChange(of: appearing, initial: true) { was, now in
                guard now, !was || opacity == 1 else { return }
                var still = Transaction()
                still.disablesAnimations = true
                withTransaction(still) {
                    opacity = 0
                    rise = AnswerAppearance.rise
                }
                DispatchQueue.main.async {
                    withAnimation(.timingCurve(0.33, 1, 0.68, 1,
                                               duration: AnswerAppearance.duration)) {
                        opacity = 1
                        rise = 0
                    }
                }
            }
    }
}
