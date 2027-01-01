# For pipewire's build: EL 10 has the library and not its headers. A system takes EL's.
Source9000: sources.sha256
Name:           libldac
Version:        2.0.2.3
Release:        1%{?dist}
Summary:        LDAC, Sony's audio codec for Bluetooth
License:        Apache-2.0
URL:            https://github.com/EHfive/ldacBT
Source0:        ldacBT-%{version}.tar.gz
BuildRequires:  cmake gcc

%description
Encodes sound for Bluetooth headphones that know LDAC.

%package devel
Summary:        Headers of LDAC
Requires:       %{name}%{?_isa} = %{version}-%{release}

%description devel
For programs that use LDAC.

%prep
(cd %{_sourcedir} && sha256sum --quiet -c %{SOURCE9000})
%autosetup -n ldacBT

%build
%cmake -DLDAC_SOFT_FLOAT=OFF -DINSTALL_LIBDIR=%{_libdir}
%cmake_build

%install
%cmake_install

%files
%license LICENSE
%{_libdir}/libldacBT_*.so*

%files devel
%{_includedir}/ldac
%{_libdir}/pkgconfig/ldacBT-*.pc
