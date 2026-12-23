function result = vms_fullcar(caseFile,options)
%VMS_FULLCAR Run the native VMS solver in normal Simulink simulation.
%   r = vms_fullcar() replays the mixed-road example.
%   u is an (N+1)-by-20 matrix at the exact model sample times. Each group
%   of four columns is FL FR RL RR. See PORTS.md for units and timing.
%   r = vms_fullcar(file,Mode=3,Input=u) supplies commands and test plates.
%   FeedbackGain maps the 36 states to four additional body forces in N.
arguments
    caseFile (1,1) string = ""
    options.Mode (1,1) double {mustBeMember(options.Mode,0:3)} = 0
    options.Input (:,20) double {mustBeReal,mustBeFinite} = zeros(0,20)
    options.FeedbackGain (4,36) double {mustBeReal,mustBeFinite} = zeros(4,36)
end

model = 'VMSFullCar14';
wasLoaded = bdIsLoaded(model);
originalPath = path;
clean = onCleanup(@() restoreModel(model,wasLoaded,originalPath));
[~,root] = vms_setup(false);
if caseFile == ""
    caseFile = fullfile(root,'examples','full','advanced.json');
end
assert(isfile(caseFile),'VMS:MissingCase','Select a full-car JSON file.')
fileInfo = dir(caseFile);
assert(isscalar(fileInfo) && fileInfo.bytes <= 8*1024*1024,'VMS:FileSize', ...
    'The full-car input is limited to 8 MiB.')
% Keep the original text so a 64-bit integer seed survives MATLAB decoding.
source = fileread(caseFile,'Encoding','UTF-8');
cfg = jsondecode(source);
if isstruct(cfg) && isscalar(cfg) && isfield(cfg,'kind') && isequal(cfg.kind,'vms-lab')
    error('VMS:LabSession', ...
        'Supply a standalone full-car case. This block does not execute lab sensors, traffic, ECU or driver recordings.')
end
assert(isstruct(cfg) && isscalar(cfg) && isfield(cfg,'model') && ...
    isstruct(cfg.model) && isscalar(cfg.model) && isfield(cfg.model,'id') && ...
    isequal(cfg.model.id,'full-car-14') && isfield(cfg,'solver'), ...
    'VMS:FullCase','Expected a full-car-14 case JSON object.')
h = cfg.solver.step_us;
n = cfg.solver.duration_us / h;
validateattributes(h,{'double'},{'scalar','real','integer','>=',1,'<=',1000})
validateattributes(n,{'double'},{'scalar','real','integer','>=',1,'<=',40000})
dt = h * 1e-6;
t = (0:n)' * dt;
u = options.Input;
if isempty(u)
    assert(options.Mode==0,'VMS:InputRequired', ...
        'External commands and road plates require an explicit Input matrix.')
    u = zeros(n+1,20);
end
assert(size(u,1)==n+1,'VMS:InputSize', ...
    'Expected %d samples including both simulation endpoints.',n+1)
if bitand(options.Mode,2)==0
    assert(~any(u(:,1:4),'all'),'VMS:RoadDisabled','Use Mode 2 or 3 for external plates.')
end
if bitand(options.Mode,1)==0
    assert(~any(u(:,5:16),'all'),'VMS:ControlsDisabled','Use Mode 1 or 3 for external commands.')
end

signals = Simulink.SimulationData.Dataset;
for k = 1:5
    s = timeseries(u(:,(k-1)*4+(1:4)),t);
    s = setinterpmethod(s,'zoh');
    signals = signals.addElement(s);
end
in = Simulink.SimulationInput(model);
in = in.setVariable('vms_case_json',source,'Workspace',model);
in = in.setVariable('vms_mode',options.Mode,'Workspace',model);
in = in.setVariable('vms_ts',dt,'Workspace',model);
in = in.setVariable('vms_stop',t(end),'Workspace',model);
in = in.setVariable('vms_feedback_gain',options.FeedbackGain,'Workspace',model);
in = in.setModelParameter('StartTime','0','StopTime',sprintf('%.17g',t(end)), ...
    'FixedStep',sprintf('%.17g',dt),'SimulationMode','normal','SaveFormat','Dataset', ...
    'SaveTime','on','SaveOutput','on','ReturnWorkspaceOutputs','on');
in = in.setExternalInput(signals);
out = sim(in);
x = out.yout{1}.Values.Data;
y = out.yout{2}.Values.Data;
a = out.yout{3}.Values.Data;
assert(isequal(size(x),[n+1,36]) && isequal(size(y),[n+1,43]) && ...
    isequal(size(a),[n+1,4]) && isequal(size(out.tout),size(t)) && ...
    max(abs(out.tout - t)) <= 32*eps(max(t(end),1)) && ...
    all(isfinite([x y a]),'all'),'VMS:InvalidOutput','Check signal sizes and sample times.')
result = struct('time_s',out.tout,'state',x,'observations',y,'force_n',a, ...
    'case_id',string(cfg.case_id),'mode',options.Mode,'step_us',h);
end

function restoreModel(model,wasLoaded,originalPath)
if ~wasLoaded && bdIsLoaded(model) && strcmp(get_param(model,'Dirty'),'off')
    close_system(model,0)
end
if ~wasLoaded
    path(originalPath)
end
end
