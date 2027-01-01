# For mesa-aurora's build: EL 10 has none. Of its LLVM's major version, with the headers of that release's
# spirv-headers-tag.conf, which are newer than EL's.
%global headers 5c6004e758e0c80185ef2cee93ae5c10fa342a5b

Source9000: sources.sha256
Name:           spirv-llvm-translator
Version:        22.1.10
Release:        1%{?dist}
Summary:        Translator between LLVM IR and SPIR-V
License:        NCSA
URL:            https://github.com/KhronosGroup/SPIRV-LLVM-Translator
Source0:        spirv-llvm-translator-%{version}.tar.gz
Source1:        spirv-headers-%{headers}.tar.gz
BuildRequires:  cmake gcc-c++ ninja-build pkgconf-pkg-config spirv-tools-devel zlib-devel
BuildRequires:  (llvm-devel >= 22 with llvm-devel < 23) llvm-static

%description
A library and a tool that translate between LLVM IR and SPIR-V.

%package devel
Summary:        Development files for %{name}
Requires:       %{name}%{?_isa} = %{version}-%{release}
Requires:       llvm-devel

%description devel
Headers of the LLVM/SPIR-V translator.

%prep
(cd %{_sourcedir} && sha256sum --quiet -c %{SOURCE9000})
%autosetup -n SPIRV-LLVM-Translator-%{version} -a 1

%build
%cmake -G Ninja -DCMAKE_BUILD_TYPE=Release -DLLVM_LIBDIR_SUFFIX=64 -DBUILD_SHARED_LIBS=ON \
    -DLLVM_EXTERNAL_SPIRV_HEADERS_SOURCE_DIR=$PWD/SPIRV-Headers-%{headers}
%cmake_build

%install
%cmake_install

%files
%license LICENSE.TXT
%{_bindir}/llvm-spirv
%{_libdir}/libLLVMSPIRVLib.so.*

%files devel
%{_includedir}/LLVMSPIRVLib
%{_libdir}/libLLVMSPIRVLib.so
%{_libdir}/pkgconfig/LLVMSPIRVLib.pc
