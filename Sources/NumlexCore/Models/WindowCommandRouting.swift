/// Which notebook window answers a menu command.
///
/// Menu commands reach every open window (the model is shared, the
/// receivers are per window), so without an owner a single Delete Sheet
/// would run once per window and delete that many sheets. Exactly one
/// registered window answers: the key window, else the main window, else
/// the frontmost notebook (a Settings window may be key), else the first
/// one registered.
public enum WindowCommandRouting {
    public static func target(registered: [Int], key: Int?, main: Int?,
                              frontToBack: [Int]) -> Int? {
        for candidate in [key, main].compactMap({ $0 }) + frontToBack
        where registered.contains(candidate) {
            return candidate
        }
        return registered.first
    }
}
