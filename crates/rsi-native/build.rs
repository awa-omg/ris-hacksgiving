fn main() {
    println!("cargo:rerun-if-changed=native/metrics");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include("native/metrics/include")
        .file("native/metrics/src/rsi_metrics.cpp")
        .flag_if_supported("-Wall")
        .flag_if_supported("-Wextra")
        .flag_if_supported("-Wpedantic")
        .flag_if_supported("-Werror")
        .compile("rsi_metrics");
}
