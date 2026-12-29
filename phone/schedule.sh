# Run each walk in its own errexit scope. Record failures without suppressing
# steps inside other walks. Each Mac has one simulator active at a time.
capture() {
    walk "$@" &
    local run=$!
    wait "$run" || status=1
}

run_matrix() {
    # Scenario, fresh simulator model and Black (1) or Night (0).
    case "$1" in
        pictures)
            capture pictures "iPhone 17 Pro Max" 1
            capture pictures-night "iPhone 17 Pro Max" 0 ;;
        small)
            capture scan "iPhone 17 Pro Max" 0
            capture small-black "iPhone 17e" 1 ;;
        large) capture phone "iPhone 17 Pro Max" 0 ;;
        all)
            run_matrix pictures
            run_matrix small
            run_matrix large ;;
        *) echo "Unknown walk group" >&2; exit 2 ;;
    esac
}
