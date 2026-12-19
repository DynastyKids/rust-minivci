// MiniVCI-RS Jenkins pipeline.
//
// Agent labels (rename to match your Jenkins nodes):
//   docker   - Linux node with Docker; builds Windows x86/x64 (MinGW) and
//              Linux x86/x64/arm64/armv7 inside ci/linux.Dockerfile
//   windows  - Windows node with Rust (rustup) + Visual Studio Build Tools;
//              builds MSVC x86/x64/arm64 and runs the 32/64-bit DLL tests
//   macos    - Mac node with Rust + Xcode command line tools; universal build
// Untick a platform in "Build with Parameters" if you have no node for it.
pipeline {
    agent none
    options {
        timestamps()
        buildDiscarder(logRotator(numToKeepStr: '20', artifactNumToKeepStr: '10'))
        timeout(time: 90, unit: 'MINUTES')
    }
    parameters {
        booleanParam(name: 'BUILD_LINUX',   defaultValue: true,  description: 'Linux 节点 (Docker): 测试 + Windows MinGW + Linux 全架构')
        booleanParam(name: 'BUILD_WINDOWS', defaultValue: true,  description: 'Windows 节点: MSVC x86/x64/arm64 + 32/64 位 DLL 实测')
        booleanParam(name: 'BUILD_MACOS',   defaultValue: false, description: 'macOS 节点: arm64 + x86_64 通用二进制')
    }
    stages {
        stage('Build') {
            parallel {
                stage('Linux + Windows (MinGW)') {
                    when { expression { params.BUILD_LINUX } }
                    agent {
                        dockerfile {
                            filename 'ci/linux.Dockerfile'
                            label 'docker'
                            args '-v cargo-registry:/usr/local/cargo/registry'
                        }
                    }
                    steps {
                        sh 'cargo test --workspace'
                        sh 'cargo clippy --workspace -- -D warnings'
                        sh 'scripts/build-all.sh'
                    }
                    post {
                        success { archiveArtifacts artifacts: 'dist/*.zip', fingerprint: true }
                    }
                }
                stage('Windows (MSVC)') {
                    when { expression { params.BUILD_WINDOWS } }
                    agent { label 'windows' }
                    steps {
                        powershell 'rustup target add i686-pc-windows-msvc x86_64-pc-windows-msvc aarch64-pc-windows-msvc'
                        // Loads the real mvci_j2534.dll through its stdcall C ABI (tests/ffi.rs)
                        bat 'cargo test --workspace --target i686-pc-windows-msvc'
                        bat 'cargo test --workspace --target x86_64-pc-windows-msvc'
                        powershell '.\\scripts\\build-windows.ps1'
                    }
                    post {
                        success { archiveArtifacts artifacts: 'dist/*.zip', fingerprint: true }
                    }
                }
                stage('macOS (universal)') {
                    when { expression { params.BUILD_MACOS } }
                    agent { label 'macos' }
                    steps {
                        sh 'cargo test --workspace'
                        sh 'scripts/build-macos.sh'
                    }
                    post {
                        success { archiveArtifacts artifacts: 'dist/*.zip', fingerprint: true }
                    }
                }
            }
        }
    }
}
