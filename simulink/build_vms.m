function build_vms
%BUILD_VMS Build the Win64 CPU solver and MEX without loading a model.
assert(ispc && strcmp(computer('arch'),'win64'),'A Win64 MATLAB host is required.')
here = fileparts(mfilename('fullpath'));
root = fileparts(here);
assert(isfile(fullfile(root, 'Cargo.toml')), ...
    'Run build_vms from a source checkout. A packaged kit already contains the MEX.')
assert(~bdIsLoaded('VMSFullCar14'), ...
    'Save and close the VMSFullCar14 model before rebuilding the MEX.')
clear vms_vehicle_sfun
out = fullfile(root,'target','vms06-mex');
if ~isfolder(out)
    mkdir(out)
end
old = pwd;
restoreDirectory = onCleanup(@() cd(old));
cd(root)
% MATLAB may have started before the local development shell. Only the
% current invocation needs the optional project-local Rust toolchain.
oldPath = getenv('PATH');
oldHome = getenv('CARGO_HOME');
dev = fullfile(getenv('LOCALAPPDATA'), 'VehicleMotionSim', 'dev');
bin = fullfile(dev,'rust-1.100.1','bin');
if system('where.exe cargo.exe >NUL 2>&1') ~= 0 && isfile(fullfile(bin,'cargo.exe'))
    restorePath = onCleanup(@() setenv('PATH',oldPath));
    restoreHome = onCleanup(@() setenv('CARGO_HOME',oldHome));
    setenv('PATH',[bin pathsep oldPath])
    setenv('CARGO_HOME',fullfile(dev,'cargo'))
end
status = system('cargo build --locked --offline --release -j 2 --target-dir target/vms06-mex -p vms-simulink');
assert(status == 0,'Rust build failed. Check the MSVC Rust toolchain and Cargo environment.')
mex('-R2018a',['-I' fullfile(matlabroot,'simulink','include')], ...
    '-outdir',out,fullfile(here,'src','vms_vehicle_sfun.c'), ...
    fullfile(out,'release','vms_simulink.lib'), ...
    '-lkernel32','-lntdll','-luserenv','-lws2_32','-ldbghelp','-lsynchronization')
end
