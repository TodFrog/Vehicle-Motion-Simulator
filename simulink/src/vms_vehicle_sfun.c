#define S_FUNCTION_NAME vms_vehicle_sfun
#define S_FUNCTION_LEVEL 2
#include "simstruc.h"
#include <stdint.h>
#include <string.h>

/* Rust returns opaque, non-reused keys. Never dereference a key. */
extern uintptr_t vms_open(const char *, size_t, unsigned, double *);
extern void vms_close(uintptr_t);
extern int vms_read(uintptr_t, double, double *, size_t, double *, size_t);
extern int vms_advance(uintptr_t, double, const double *, size_t);

static uintptr_t create_vehicle(SimStruct *S, double *dt)
{
    const mxArray *json = ssGetSFcnParam(S, 0);
    const mxArray *mode = ssGetSFcnParam(S, 1);
    char *bytes;
    double m;
    size_t i;
    uintptr_t key;
    if (!mxIsChar(json) || mxGetNumberOfDimensions(json)!=2 || mxGetM(json)!=1 ||
        mxIsEmpty(json) || mxGetN(json)>8388608 || mxIsSparse(json)) {
        ssSetErrorStatus(S,"Expected a row char vector containing full-car case JSON.");
        return 0;
    }
    for (i=0; i<mxGetN(json); ++i) {
        if (!mxGetChars(json)[i]) {
            ssSetErrorStatus(S,"Embedded NUL in case JSON.");
            return 0;
        }
    }
    if (!mxIsNumeric(mode) || mxIsComplex(mode) || mxIsSparse(mode) ||
        mxGetNumberOfElements(mode)!=1 ||
        !((m=mxGetScalar(mode))>=0 && m<=3 && m==(unsigned)m)) {
        ssSetErrorStatus(S,"Expected a scalar integer mode from 0 through 3.");
        return 0;
    }
    bytes = mxArrayToUTF8String(json);
    if (!bytes) {
        ssSetErrorStatus(S,"Cannot convert case to UTF-8.");
        return 0;
    }
    key = vms_open(bytes,strlen(bytes),(unsigned)m,dt);
    mxFree(bytes);
    if (!key) ssSetErrorStatus(S,"Invalid full-car case or initialization failed. Validate the same JSON with the VMS CLI.");
    return key;
}

static void mdlInitializeSizes(SimStruct *S)
{
    ssSetNumSFcnParams(S,2);
    if (ssGetNumSFcnParams(S)!=ssGetSFcnParamsCount(S)) return;
    ssSetSFcnParamTunable(S,0,0);
    ssSetSFcnParamTunable(S,1,0);
    ssSetNumContStates(S,0);
    ssSetNumDiscStates(S,0);
    if (!ssSetNumInputPorts(S,1)) return;
    ssSetInputPortWidth(S,0,20);
    ssSetInputPortDataType(S,0,SS_DOUBLE);
    ssSetInputPortComplexSignal(S,0,COMPLEX_NO);
    ssSetInputPortRequiredContiguous(S,0,1);
    ssSetInputPortDirectFeedThrough(S,0,0);
    if (!ssSetNumOutputPorts(S,2)) return;
    ssSetOutputPortWidth(S,0,36);
    ssSetOutputPortWidth(S,1,43);
    ssSetOutputPortDataType(S,0,SS_DOUBLE);
    ssSetOutputPortDataType(S,1,SS_DOUBLE);
    ssSetOutputPortComplexSignal(S,0,COMPLEX_NO);
    ssSetOutputPortComplexSignal(S,1,COMPLEX_NO);
    ssSetNumSampleTimes(S,1);
    ssSetNumPWork(S,1);
    ssSetOperatingPointCompliance(S,DISALLOW_OPERATING_POINT);
    ssSetOptions(S,SS_OPTION_CALL_TERMINATE_ON_EXIT);
}

static void mdlInitializeSampleTimes(SimStruct *S)
{
    double dt;
    uintptr_t key = create_vehicle(S,&dt);
    if (!key) return;
    vms_close(key);
    ssSetSampleTime(S,0,dt);
    ssSetOffsetTime(S,0,0.0);
}

#define MDL_START
static void mdlStart(SimStruct *S)
{
    double dt;
    uintptr_t key;
    ssSetPWorkValue(S,0,NULL);
    if (ssGetTStart(S)!=0.0) {
        ssSetErrorStatus(S,"VMS requires start time zero.");
        return;
    }
    key = create_vehicle(S,&dt);
    if (!key) return;
    ssSetPWorkValue(S,0,(void *)key);
    if (dt!=ssGetSampleTime(S,0)) ssSetErrorStatus(S,"Inconsistent VMS sample time.");
}

static void check_result(SimStruct *S,int code)
{
    switch (code) {
        case 0: return;
        case 1: ssSetErrorStatus(S,"VMS instance or buffer error."); break;
        case 2: ssSetErrorStatus(S,"VMS tick time mismatch. Check step_us, duration_us and start time."); break;
        case 3: ssSetErrorStatus(S,"Invalid VMS input. Check finiteness and active port limits."); break;
        case 4: ssSetErrorStatus(S,"VMS state, observation or integration rate outside model range. Check step_us and port limits."); break;
        case 6: ssWarning(S,"VMS accepted a step at the tire subdivision limit. Repeat with a smaller step_us and check convergence."); break;
        default: ssSetErrorStatus(S,"VMS internal failure."); break;
    }
}

static void mdlOutputs(SimStruct *S,int_T tid)
{
    check_result(S,vms_read((uintptr_t)ssGetPWorkValue(S,0),ssGetTaskTime(S,tid),
        ssGetOutputPortRealSignal(S,0),36,ssGetOutputPortRealSignal(S,1),43));
}

#define MDL_UPDATE
static void mdlUpdate(SimStruct *S,int_T tid)
{
    check_result(S,vms_advance((uintptr_t)ssGetPWorkValue(S,0),ssGetTaskTime(S,tid),
        ssGetInputPortRealSignal(S,0),20));
}

static void mdlTerminate(SimStruct *S)
{
    if (ssGetPWork(S)) {
        vms_close((uintptr_t)ssGetPWorkValue(S,0));
        ssSetPWorkValue(S,0,NULL);
    }
}

#include "simulink.c"
