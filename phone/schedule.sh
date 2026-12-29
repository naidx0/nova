# Run each walk in its own errexit scope. Record failures without suppressing
# steps inside other walks. Each Mac has one simulator active at a time.
capture() {
    walk "$@" &
    local run=$!
    wait "$run" || status=1
}

run_matrix() {
    case "$1" in
        pictures) capture pictures "iPhone 17 Pro Max" 0 0 primary ;;
        small)
            capture scan "iPhone 17 Pro Max" 0 0 primary
            capture small-night "iPhone 17e" 0 1 primary
            capture small-ultra "iPhone 17e" 1 1 primary ;;
        large)
            capture phone "iPhone 17 Pro Max" 0 0 primary
            capture large-night "iPhone 17 Pro Max" 0 1 primary
            capture large-ultra "iPhone 17 Pro Max" 1 1 primary ;;
        all)
            run_matrix pictures
            run_matrix small
            run_matrix large ;;
        *) echo "Unknown walk group" >&2; exit 2 ;;
    esac
}
