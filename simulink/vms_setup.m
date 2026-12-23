function [model, root] = vms_setup(openModel)
%VMS_SETUP Add this kit's MEX to the session and load its full-car diagram.
%   vms_setup opens the model. No path or project settings are saved to disk.
arguments
    openModel (1,1) logical = true
end
here = fileparts(mfilename('fullpath'));
root = fileparts(here);
model = 'VMSFullCar14';
modelFile = fullfile(here,[model '.slx']);
if isfile(fullfile(here, 'bin', ['vms_vehicle_sfun.' mexext]))
    mexDir = fullfile(here,'bin');
else
    mexDir = fullfile(root,'target','vms06-mex');
end
mexFile = fullfile(mexDir,['vms_vehicle_sfun.' mexext]);
assert(ispc && isfile(mexFile),'VMS:MissingMex', ...
    'A Win64 MEX is required. Use the kit or run build_vms in a source checkout.')
if bdIsLoaded(model)
    assert(strcmpi(get_param(model,'FileName'),modelFile),'VMS:OtherModel', ...
        'A different VMSFullCar14 is open. Save and close it before using this kit.')
end
[~,loaded] = inmem('-completenames');
for j = 1:numel(loaded)
    [folder,name] = fileparts(loaded{j});
    if strcmpi(name,'vms_vehicle_sfun')
        assert(strcmpi(folder,mexDir),'VMS:OtherMex', ...
            'Another kit is loaded. Close its diagram and clear vms_vehicle_sfun first.')
    end
end
addpath(mexDir)
assert(strcmpi(which('vms_vehicle_sfun'),mexFile),'VMS:ShadowedMex', ...
    'Another vms_vehicle_sfun is earlier in the MATLAB search path.')
if ~bdIsLoaded(model)
    load_system(modelFile)
end
if openModel
    open_system(model)
end
end
