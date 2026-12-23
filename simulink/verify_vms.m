function report = verify_vms(reportFile)
%VERIFY_VMS Compare a local CLI and Simulink model, then exercise all ports.
%   verify_vms("new-report.json") also writes a new JSON report after success.
arguments
    reportFile (1,1) string = ""
end
assert(reportFile=="" || ~isfile(reportFile),'VMS:ReportExists','Use a new report path.')
here = fileparts(mfilename('fullpath'));
root = fileparts(here);
cases = fullfile(root,'examples','full');
exe = fullfile(root,'vms.exe');
if ~isfile(exe)
    exe = fullfile(root,'target','release','vms.exe');
end
assert(isfile(exe),'VMS:MissingCLI','Build the release CLI or use the Win64 kit.')
cliDigest = digest(exe);
scratch = tempname;
[ok,~,id] = mkdir(scratch);
assert(ok && isempty(id),'VMS:TempDir','Could not create a fresh directory for the comparison.')
deleteScratch = onCleanup(@() rmdir(scratch,'s'));
oldPath = path;
loaded = bdIsLoaded('VMSFullCar14');
restore = onCleanup(@() finish(loaded,oldPath));
model = vms_setup(false);
assert(strcmp(get_param(model,'Dirty'),'off'),'VMS:EditedModel', ...
    'Use a saved copy of the unmodified model to verify the kit.')
labels = ["bump";"advanced";"rig";"rough";"lateral";"slip";"contact";"driving";"aero";"ioniq5";"rk4"];
rows = zeros(numel(labels),1);
signals = rows;
errorScaled = rows;
timeError_s = rows;
steerError_rad = rows;
wheelTorqueError_Nm = rows;
stepUs = rows;
sourceSHA256 = strings(numel(labels),1);
for i=1:numel(labels)
    file = fullfile(cases, labels(i)+".json");
    if labels(i)=="rk4"
        cfg = jsondecode(fileread(fullfile(cases,'advanced.json')));
        cfg.solver.method = 'rk4';
        cfg.solver.duration_us = 450000;
        file = fullfile(scratch,'reference.json');
        % Preserve the heterogeneous road component array and exact JSON
        % types by changing only the example solver section.
        src = fileread(fullfile(cases,'advanced.json'));
        src = regexprep(src,'"solver"\s*:\s*\{[^}]*\}', ...
            ['"solver":' jsonencode(cfg.solver)]);
        writelines(string(src),file,Encoding="UTF-8")
    end
    r = vms_fullcar(file);
    stepUs(i) = r.step_us;
    sourceSHA256(i) = digest(file);
    actual = [r.time_s, r.state(:,1:28), r.observations, r.state(:,29:36)];
    if labels(i)=="bump"
        assert(all(actual(:,73:80)==0,'all'),'Unexpected baseline tire state.')
        actual = actual(:,1:72);
    end
    % The command uses only the kit's own files and a fresh temp directory.
    assert(~any(contains([string(exe),string(file),string(scratch)],["%","!"])), ...
        'Move the kit and temporary directory to paths without %% or ! before verification.')
    cmd = sprintf('"%s" run "%s" --runs-dir "%s"',exe,file,scratch);
    [code,text] = system(cmd);
    assert(code==0,'VMS:CliError','CLI execution failed. %s',text)
    receipt = jsondecode(text);
    assert(strcmp(receipt.status,'succeeded') && receipt.samples==size(actual,1), ...
        'Unexpected CLI status or length.')
    ref = readmatrix(fullfile(scratch,receipt.run_id,'signals.csv'),NumHeaderLines=1);
    assert(isequal(size(actual),size(ref)) && all(isfinite(ref),'all'), ...
        'Unexpected reference dimensions or missing data.')
    rows(i) = size(ref,1);
    signals(i) = size(ref,2)-1;
    errorScaled(i) = max(max(abs(actual-ref),[],1)./max(1,max(abs(ref),[],1)));
    timeError_s(i) = max(abs(actual(:,1)-ref(:,1)));
    steerError_rad(i) = max(abs(actual(:,69:72)-ref(:,69:72)),[],'all');
    wheelTorqueError_Nm(i) = max(abs(actual(:,65:68)-ref(:,65:68)),[],'all');
    assert(errorScaled(i)<=1e-10,'VMS:Mismatch','%s exceeds comparison tolerance.',labels(i))
    if labels(i)=="advanced"
        reference = r;
    end
end
report.replay = table(labels,rows,signals,errorScaled,stepUs,sourceSHA256, ...
    timeError_s,steerError_rad,wheelTorqueError_Nm);
report.samples = sum(rows);
report.maxScaledError = max(errorScaled);
report.matlab = version;
report.simulink = getfield(ver('simulink'),'Version');
report.ports = checkPorts(fullfile(cases,'rig.json'),reference);
report.aero = checkAero(fullfile(cases,'aero.json'),scratch);
[code,text] = system(sprintf('"%s" version',exe));
assert(code==0,'Reading the CLI version failed.')
info = jsondecode(text);
report.version = info.app_version;
assert(strcmp(report.version,'0.6.0'),'VMS:Version','Expected the 0.6.0 CLI.')
report.exe_sha256 = digest(exe);
assert(strcmp(cliDigest,report.exe_sha256),'VMS:ChangedCLI','CLI changed during the comparison.')
report.mex_sha256 = digest(which('vms_vehicle_sfun'));
report.model_sha256 = digest(fullfile(here,[model '.slx']));
report.status = 'passed';
disp(report.replay(:,1:5))
disp(report.ports)
disp(report.aero)
if reportFile ~= ""
    text = jsonencode(report,PrettyPrint=true);
    assert(java.io.File(char(reportFile)).createNewFile(), ...
        'VMS:ReportExists','Report path exists or could not be reserved.')
    writelines(string(text),reportFile,Encoding="UTF-8")
end
end

function checks = checkAero(file,scratch)
source = fileread(file);
cfg = jsondecode(source);
assert(strcmp(cfg.model.version,'1.3.0') && cfg.controls.program.pedal>0 && ...
    cfg.vehicle.aero.cd>0,'Expected a driving case with drag and pedal input.')
rows = 1+cfg.solver.duration_us/cfg.solver.step_us;
% The external zero commands must suppress both pedal and steer, but not drag.
coast = vms_fullcar(file,Mode=1,Input=zeros(rows,20));
assert(all(coast.observations(:,36:43)==0,'all'),'VMS:Commands','JSON commands leaked into Mode 1.')
cfg.vehicle.aero.cd = 0;
zeroFile = fullfile(scratch,'no-drag.json');
% JSON re-encoding can turn the integer duration 5000000 into 5e6.
% Keep every original token except the drag coefficient.
zeroText = regexprep(source,'"cd"\s*:\s*[0-9.eE+-]+','"cd":0','once');
assert(isequal(jsondecode(zeroText),cfg),'VMS:DragCase','Expected only cd to change.')
writelines(string(zeroText),zeroFile,Encoding="UTF-8")
zero = vms_fullcar(zeroFile,Mode=1,Input=zeros(rows,20));
checks.endSpeed_mps = coast.state(end,15);
checks.zeroCdEndSpeed_mps = zero.state(end,15);
assert(checks.endSpeed_mps < checks.zeroCdEndSpeed_mps,'VMS:Drag','Expected drag during coasting.')
labFile = fullfile(scratch,'session.json');
session = ['{"schema_version":"1.0","kind":"vms-lab","case":' source ',"lab":{}}'];
writelines(string(session),labFile,Encoding="UTF-8")
assertRejected(@() vms_fullcar(labFile),'VMS:LabSession')
checks.labSessionRejected = true;
checks.externalZeroCommands = true;
end

function hex = digest(name)
fid = fopen(name,'rb');
assert(fid>=0,'VMS:Digest','Cannot read %s',name)
cleanup = onCleanup(@() fclose(fid));
md = java.security.MessageDigest.getInstance('SHA-256');
while ~feof(fid)
    bytes = fread(fid,2^20,'*uint8');
    if ~isempty(bytes)
        md.update(typecast(bytes,'int8'))
    end
end
hex = lower(reshape(dec2hex(typecast(md.digest(),'uint8'),2).',1,[]));
end

function checks = checkPorts(rig,reference)
plates = zeros(4001,20);
plates(501:1200,1) = 0.01;
p = vms_fullcar(rig,Mode=2,Input=plates);
assert(isequal(p.observations(2:end,4:7),plates(1:end-1,1:4)) && ...
    p.observations(502,8) > p.observations(501,8)+1000,'Plate feedback or timing error.')
u = zeros(size(reference.state,1),20);
u(1001:end,5:8) = repmat([0.02 0.02 -0.01 -0.01],size(u,1)-1000,1);
u(1:100,9:12) = repmat([10 20 30 40],100,1);
u(201:300,13:16) = 150;
steered = vms_fullcar("",Mode=1,Input=u);
assert(isequal(steered.observations(2:end,40:43),u(1:end-1,5:8)) && ...
    all(steered.observations(1,40:43)==0) && ...
    isequal(steered.observations(2,36:39),u(1,9:12)) && ...
    all(steered.observations(202,36:39)<0),'External steering or torque timing error.')
u(1:40,1:4) = repmat([0.001 0.002 0.003 0.004],40,1);
u(301:450,17:20) = repmat([30 40 50 60],150,1);
both = vms_fullcar("",Mode=3,Input=u);
assert(isequal(both.observations(2:end,4:7),u(1:end-1,1:4)) && ...
    isequal(both.observations(2:end,40:43),u(1:end-1,5:8)) && ...
    isequal(both.force_n,u(:,17:20)),'Combined input mode failed.')
gain = zeros(4,36);
gain(:,17:19) = -1100*[ones(4,1),[0.8;-0.8;0.8;-0.8],[-1.2;-1.2;1.6;1.6]];
feedback = vms_fullcar("",FeedbackGain=gain);
expected = max(-3500,min(3500,feedback.state*gain'));
checks.feedbackError_N = max(abs(expected-feedback.force_n),[],'all');
checks.maxCommand_N = max(abs(feedback.force_n),[],'all');
assert(checks.feedbackError_N < 1e-9 && checks.maxCommand_N>1 && ...
    max(abs(feedback.state-reference.state),[],'all')>1e-6,'Closed-loop check failed.')
assertRejected(@() vms_fullcar(rig,Mode=0,Input=plates),'VMS:RoadDisabled')
assertRejected(@() vms_fullcar(rig,Mode=3),'VMS:InputRequired')
assertRejected(@() vms_fullcar(rig,Mode=2,Input=plates(2:end,:)),'VMS:InputSize')
invalid = plates;
invalid(2,17) = 20001;
assertRejected(@() vms_fullcar(rig,Mode=2,Input=invalid),'Invalid VMS input')
invalid = plates;
invalid(2,13) = 20000;
assertRejected(@() vms_fullcar(rig,Mode=3,Input=invalid),'Invalid VMS input')
restart = vms_fullcar(rig,Mode=2,Input=plates);
assert(isequal(p.state,restart.state) && isequal(p.observations,restart.observations), ...
    'State leaked from another run.')
checks.restartIdentical = true;
checks.rejected = 5;
checks.modes = 0:3;
end

function assertRejected(run,fragment)
try
    run();
catch ex
    if contains(ex.identifier,fragment) || contains(getReport(ex,'extended','hyperlinks','off'),fragment)
        return
    end
    rethrow(ex)
end
error('VMS:ExpectedFailure','The invalid case passed. Expected %s.',fragment)
end

function finish(loaded,oldPath)
if ~loaded && bdIsLoaded('VMSFullCar14') && strcmp(get_param('VMSFullCar14','Dirty'),'off')
    close_system('VMSFullCar14',0)
end
path(oldPath)
end
