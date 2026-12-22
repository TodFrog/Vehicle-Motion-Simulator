function [runs, fig] = demo_vms(showFigure)
%DEMO_VMS Apply state feedback to the 14-DOF car on the same asymmetric road.
%   runs = demo_vms(false) returns both normal-mode Simulink runs without a UI.
%   [runs,fig] = demo_vms opens a four-panel comparison.
arguments
    showFigure (1,1) logical = true
end
% Wheel order FL, FR, RL, RR. The attachment velocity in the small-angle
% model is vz + y*roll_rate - x*pitch_rate. This geometry is specific to
% the supplied sedan example. The diagram limits the feedback to +/-3500 N.
x = [1.2; 1.2; -1.6; -1.6];
y = [0.8; -0.8; 0.8; -0.8];
gain = zeros(4,36);
gain(:,17:19) = -1100 * [ones(4,1), y, -x];
runs.passive = vms_fullcar();
runs.feedback = vms_fullcar("",FeedbackGain=gain);
runs.gain = gain;
fig = [];
if ~showFigure
    return
end
t = runs.passive.time_s;
fig = figure('Name','VMS | Mixed road at 54 km/h','Color','w', ...
    'Position',[80 80 1080 730],'NumberTitle','off');
tiles = tiledlayout(fig,2,2,'TileSpacing','compact','Padding','compact');
title(tiles,'Mixed road at 54 km/h  |  14 DOF  |  0.5 ms')
blue = [0.09 0.29 0.55];
red = [0.65 0.10 0.23];
ax = nexttile(tiles);
lines = plot(ax,t,1000*runs.passive.observations(:,4:5),'LineWidth',1.2);
lines(1).Color = blue;
lines(2).Color = [0.02 0.47 0.40];
title(ax,'Front contact heights')
ylabel(ax,'Road height (mm)')
legend(ax,{'Left','Right'},'Location','northeast','Box','off')
ax = nexttile(tiles);
plot(ax,t,runs.passive.observations(:,3),'Color',blue,'LineWidth',1.2)
title(ax,'Passive suspension')
ylabel(ax,'Vertical acceleration (m/s^2)')
passiveAx = ax;
ax = nexttile(tiles);
plot(ax,t,runs.feedback.force_n(:,1),'Color',red,'LineWidth',1.2)
title(ax,'Front left actuator command')
ylabel(ax,'Force (N)')
ax = nexttile(tiles);
plot(ax,t,runs.feedback.observations(:,3),'Color',red,'LineWidth',1.2)
title(ax,'Body velocity feedback')
ylabel(ax,'Vertical acceleration (m/s^2)')
peak = max(abs([runs.feedback.observations(:,3);runs.passive.observations(:,3)]));
set([passiveAx,ax],'YLim',[-1 1]*max(0.1,ceil(peak*5)/5))
for a = reshape(findobj(fig,'Type','axes'),1,[])
    a.XLim = [0 t(end)];
    a.XTick = 0:0.4:t(end);
    a.FontSize = 11;
    a.Box = 'off';
    grid(a,'on')
    xlabel(a,'Time (s)')
end
end
