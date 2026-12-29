import ActivityKit
import AppIntents
import Foundation

/// ActivityKit starts the app process for a LiveActivityIntent. A cold start
/// has no matching in-memory offer and can only report that no reply was sent.
struct DecisionIntent: LiveActivityIntent {
    static var title: LocalizedStringResource { "Reply to Nova" }
    static var authenticationPolicy: IntentAuthenticationPolicy { .requiresLocalDeviceAuthentication }
    static var isDiscoverable: Bool { false }

    @MainActor static var respond: (@MainActor (String, Bool) async -> String)?
    @Parameter(title: "Question") var reference: String
    @Parameter(title: "Allow") var allow: Bool

    init() {}

    init(_ reference: String, allow: Bool) {
        self.reference = reference
        self.allow = allow
    }

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        let message = await Self.respond?(reference, allow) ?? "Not sent. Open Nova."
        #if !NOVA_WIDGET
        for activity in Activity<NovaActivity>.activities {
            var state = activity.content.state
            guard state.reference == reference else { continue }
            state.reference = nil
            state.feedback = message
            await activity.update(ActivityContent(state: state, staleDate: Date().addingTimeInterval(45)))
        }
        #endif
        return .result(dialog: "\(message)")
    }
}
