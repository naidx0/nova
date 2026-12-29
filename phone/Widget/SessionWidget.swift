import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

@main
struct NovaWidgets: WidgetBundle {
    var body: some Widget {
        SessionWidget()
        WorkActivity()
    }
}

private struct Reading: TimelineEntry {
    let date = Date()
    let snapshot: CountsSnapshot?
}

private struct CountsProvider: TimelineProvider {
    func placeholder(in context: Context) -> Reading { Reading(snapshot: nil) }

    func getSnapshot(in context: Context, completion: @escaping (Reading) -> Void) {
        completion(Reading(snapshot: CountsSnapshot.read()))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<Reading>) -> Void) {
        let entry = Reading(snapshot: CountsSnapshot.read())
        completion(Timeline(entries: [entry], policy: .never))
    }
}

private struct SessionWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: SessionCounts.widgetKind, provider: CountsProvider()) { entry in
            Summary(snapshot: entry.snapshot)
                .widgetURL(GlanceDestination.sessions)
                .containerBackground(for: .widget) { Color(white: 0.07) }
        }
        .configurationDisplayName("Nova")
        .description("See how many sessions need you and how many are working.")
        .supportedFamilies([.systemSmall, .systemMedium, .accessoryRectangular])
    }
}

private struct Summary: View {
    @Environment(\.widgetFamily) private var family
    @Environment(\.showsWidgetContainerBackground) private var background
    let snapshot: CountsSnapshot?

    var body: some View {
        let compact = family == .accessoryRectangular
        VStack(alignment: .leading, spacing: compact ? 2 : 6) {
            if !compact {
                HStack {
                    NovaFace(lookingUp: (snapshot?.counts.waiting ?? 0) > 0)
                        .frame(width: 26, height: 26)
                    Text("Nova").font(.headline)
                }
                Spacer(minLength: 0)
            }
            if let snapshot {
                Status(counts: snapshot.counts, compact: compact)
                if snapshot.counts.offline {
                    Text("Offline").font(.caption).foregroundStyle(.secondary)
                } else {
                    Text(snapshot.date, style: .time).font(.caption).foregroundStyle(.secondary)
                        .accessibilityLabel(Text("Updated at \(snapshot.date.formatted(date: .omitted, time: .shortened))"))
                }
            } else {
                Text("Open Nova").font(.headline)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .foregroundStyle(background ? Color.white : Color.primary)
        .lineLimit(1)
        .minimumScaleFactor(0.65)
    }
}

private let askColor = Color(red: 110 / 255, green: 164 / 255, blue: 1)

private struct Status: View {
    let counts: SessionCounts
    var compact = false

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(counts.status)
                .font(compact ? .headline : .title3.weight(.semibold))
                .foregroundStyle(counts.waiting > 0 ? askColor : .primary)
                .contentTransition(.numericText())
            if counts.waiting > 0 && counts.working > 0 {
                Text("\(counts.working) working").font(.subheadline)
                    .contentTransition(.numericText())
            }
        }
        .monospacedDigit()
    }
}

private struct ActivityDetail: View {
    let state: LiveSession
    let stale: Bool

    var body: some View {
        if let feedback = state.feedback {
            Text(feedback).font(.subheadline)
        } else if let title = state.title, let detail = state.detail, !stale {
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.headline).lineLimit(1)
                if let reference = state.reference {
                    ViewThatFits(in: .vertical) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(detail).font(.caption.monospaced()).fixedSize(horizontal: false, vertical: true)
                            HStack {
                                Button(intent: DecisionIntent(reference, allow: true)) {
                                    Text("Allow").frame(maxWidth: .infinity, minHeight: 34)
                                }
                                .buttonStyle(.borderedProminent).tint(.white).foregroundStyle(.black)
                                Button(intent: DecisionIntent(reference, allow: false)) {
                                    Text("Do not allow").frame(maxWidth: .infinity, minHeight: 34)
                                }
                                .buttonStyle(.bordered)
                            }
                            .font(.subheadline.weight(.semibold))
                        }
                        .fixedSize(horizontal: false, vertical: true)
                        Text("Open to review").font(.subheadline)
                    }
                } else {
                    Text(detail).font(.subheadline).lineLimit(1)
                }
            }
            .privacySensitive()
        } else {
            Status(counts: state.counts)
            if stale {
                Text(state.counts.offline ? "Offline" : "Open Nova to refresh")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

private struct WorkActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: NovaActivity.self) { context in
            HStack(spacing: 14) {
                NovaFace(lookingUp: context.state.counts.waiting > 0)
                    .frame(width: 44, height: 44)
                VStack(alignment: .leading, spacing: 2) {
                    Text(context.state.counts.waiting > 0 ? "Needs you" : "Nova")
                        .font(.caption).foregroundStyle(.secondary)
                    ActivityDetail(state: context.state, stale: context.isStale || context.state.counts.offline)
                }
                Spacer(minLength: 0)
            }
            .padding(16)
            .foregroundStyle(.white)
            .activityBackgroundTint(Color(white: 0.07))
            .activitySystemActionForegroundColor(.white)
            .widgetURL(GlanceDestination.sessions)
        } dynamicIsland: { context in
            let counts = context.state.counts
            let stale = context.isStale || counts.offline
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    NovaFace(lookingUp: counts.waiting > 0).frame(width: 34, height: 34)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Text(counts.waiting > 0 ? "Needs you" : "Nova").font(.headline)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    ActivityDetail(state: context.state, stale: stale)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            } compactLeading: {
                NovaFace(lookingUp: counts.waiting > 0).frame(width: 20, height: 20)
            } compactTrailing: {
                IslandCount(counts: counts, stale: stale)
            } minimal: {
                IslandCount(counts: counts, stale: stale)
            }
            .widgetURL(GlanceDestination.sessions)
        }
    }
}

private struct IslandCount: View {
    let counts: SessionCounts
    let stale: Bool

    var body: some View {
        if stale {
            Image(systemName: "clock").accessibilityLabel("Open Nova to refresh")
        } else {
            Text("\(counts.highlight)")
                .font(.headline.monospacedDigit())
                .foregroundStyle(counts.waiting > 0 ? askColor : .white)
                .contentTransition(.numericText())
                .accessibilityLabel(counts.status)
        }
    }
}
