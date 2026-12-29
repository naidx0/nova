# Run each walk in its own errexit scope. Record failures without suppressing
# commands in other walks. Two lanes never share a project or DerivedData.
capture() {
    walk "$@" &
    local run=$!
    wait "$run" || status=1
}

run_matrix() {
    capture scan "iPhone 17 Pro Max" 0 0 primary
    # Keep the timing comparison free of competing simulators.
    capture phone "iPhone 17 Pro Max" 0 0 primary
    local look dark secondary
    for look in night ultra; do
        dark=0
        if [[ $look == ultra ]]; then dark=1; fi
        if [[ $1 == 2 ]]; then
            walk "small-$look" "iPhone 17e" "$dark" 1 secondary &
            secondary=$!
            capture "large-$look" "iPhone 17 Pro Max" "$dark" 1 primary
            wait "$secondary" || status=1
        else
            capture "small-$look" "iPhone 17e" "$dark" 1 primary
            capture "large-$look" "iPhone 17 Pro Max" "$dark" 1 primary
        fi
    done
}
