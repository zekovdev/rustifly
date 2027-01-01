"""Rebuild DSP probes against two source trees. No player, account or audio device needed."""
import json, os, platform, shutil, subprocess, sys
from pathlib import Path
import numpy as np
from scipy import signal
import pyloudnorm as pyln
from dsp_source import copy_dsp

HERE = Path(__file__).resolve().parent
FS = 44100
BANDS = np.array([32,64,125,250,500,1000,2000,4000,8000,16000])
DEEP = np.array([12,9,3.5,-1,-2,-1,0,0,0,0])
def normalizer(root, dest):
    """Compile the selected DSP loop from the locked dependency, without a network session."""
    import re
    cargo = Path(os.environ.get("CARGO_HOME", Path.home()/".cargo"))
    source = next((cargo/"git/checkouts").glob("librespot-*/87687cb/playback/src/player.rs"))
    lib = source.read_text(encoding="utf8")
    config = source.with_name('config.rs').read_text(encoding='utf8')
    player = (root/'src/player.rs').read_text(encoding="utf8")
    def setting(key):
        pattern = r"normalisation_" + key + r": (-?[\d.]+),"
        return (re.search(pattern, player) or re.search(pattern, config))[1]
    loop = lib.split("(true, NormalisationMethod::Dynamic) => {",1)[1]
    loop = loop.split("(true, NormalisationMethod::Basic)",1)[0].strip().rsplit("}",1)[0]
    helpers = lib[lib.index("pub fn db_to_ratio"):lib.index("pub fn coefficient_to_duration")]
    assert "1.0 / (8.0 * config.normalisation_knee_db)" in lib
    assert "attack_cf: duration_to_coefficient(Duration::from_millis(5))" in config
    assert "release_cf: duration_to_coefficient(Duration::from_millis(100))" in config
    text = """use std::time::Duration;
const DB_VOLTAGE_RATIO: f64 = 20.;
const SAMPLES_PER_SECOND: u32 = 88200;
""" + helpers + """
pub fn upstream(data:&mut [f64],normalisation_factor:f64){
 let volume = 1.;
 let mut normalisation_channel = 0usize;
 let mut normalisation_integrators = [0.0;2];
 let mut normalisation_peaks = [0.0;2];
 let normalisation_threshold_dbfs: f64 = """ + setting('threshold_dbfs') + """;
 let normalisation_knee_db: f64 = """ + setting('knee_db') + """;
 let normalisation_knee_factor = 1.0 / (8.0 * normalisation_knee_db);
 let normalisation_attack_cf = duration_to_coefficient(Duration::from_millis(5));
 let normalisation_release_cf = duration_to_coefficient(Duration::from_millis(100));
""" + loop.replace("self.config.","").replace("self.","") + "}\n"
    (dest/'normal.rs').write_text(text,encoding='utf8')

def build(root, dest):
    dest.mkdir(parents=True,exist_ok=True)
    normalizer(root,dest)
    copy_dsp(root, dest)
    shutil.copyfile(HERE/'probe.rs', dest/'probe.rs')
    exe = dest/('probe.exe' if os.name=='nt' else 'probe')
    subprocess.run(['rustc','--edition=2024','-O','-C','codegen-units=1', dest/'probe.rs','-o',exe],check=True)
    return exe

def probe(exe,x,mode='chain',fs=FS,out=None,preset=0,gain=1):
    if x.ndim==1: x=np.column_stack([x,np.zeros_like(x)])
    assert x.shape[1]==2 and np.isfinite(x).all()
    data=subprocess.check_output([exe,mode,str(fs),str(out or fs),str(preset),str(gain)],input=x.astype('<f8').tobytes())
    return np.frombuffer(data,'<f8').reshape(-1,2)

def db(v): return 20*np.log10(np.maximum(np.abs(v),1e-20))
def rms(x): return np.sqrt(np.mean(np.square(x)))
def peak(x): return np.max(np.abs(x))
def sine(f,rate=FS,n=2,phase=0): return np.sin(np.arange(rate*n)*2*np.pi*f/rate+phase)
def tp(x): return db(peak(signal.resample_poly(x,16,1,window=signal.firwin(16*128+1,1/16,window=('kaiser',12)))))

def response(p,fs,out):
    """Recover every FIR tap from a train of non-overlapping unit impulses.
    For gcd-reduced L/M, impulse residue i mod M selects a new phase."""
    import math
    g=math.gcd(fs,out)
    L,M=out//g,fs//g
    step=math.ceil(1400/M)*M+1
    t=step*np.arange(1,M+1)
    x=np.zeros(step*(M+1)); x[t]=1
    y=probe(p,x,'src',fs,out)[:,0]
    j=np.flatnonzero(y)
    i=np.rint(j*M/(L*step)).astype(int)
    offsets=j*M-i*step*L
    assert len(np.unique(offsets))==len(offsets)
    n=fs*L//5
    h=np.zeros(n)
    h[offsets%n]=y[j]/L
    freq=np.arange(0, min(50000,fs*L//2)+1,5)
    return freq,np.fft.rfft(h)[:len(freq)]

def timed_signal(p,x,rate=FS,mode="chain",preset=0,gain=1):
    tail=round(rate*.008)
    pad=np.zeros((tail,2)) if x.ndim==2 else np.zeros(tail)
    return probe(p,np.concatenate([x,pad]),mode,rate,preset=preset,gain=gain)[tail:]

def stats(p,name,folder):
    import soundfile as sf
    m={}
    def put(key,value):
        assert np.isfinite(value),key
        m[key]=float(value)
    amp=10**(-12/20)
    x=sine(997)*amp
    out=48000
    y=probe(p,x,out=out)[out//2:out*3//2]
    spec=np.abs(np.fft.rfft(y[:,0]))*2/out
    s=spec/spec[997]
    s[:20]=0; s[20001:]=0; s[997]=0
    harmonics=np.arange(2,21)*997
    put('THD',db(np.linalg.norm(s[harmonics])))
    put('THDN',db(np.linalg.norm(s)))
    put('SINAD',-m['THDN'])
    s[harmonics]=0
    put('SNR',-db(np.linalg.norm(s)))
    put('noise',db(np.linalg.norm(s)*spec[997]/np.sqrt(2)))
    put('crosstalk',peak(y[:,1]))
    np.savetxt(folder/(name+'-fft.csv'),np.c_[np.arange(len(spec)),db(spec)],delimiter=',',header='Hz,dBFS_amplitude')
    stereo=probe(p,np.c_[x,-x],out=out)
    put('phase_null',peak(stereo[:,0]+stereo[:,1]))
    # Difference tones from a CCIF-style equal-amplitude pair.
    pair=.18*(sine(19000)+sine(18000))
    c=probe(p,pair,out=out)[out//2:out*3//2,0]
    spectrum=abs(np.fft.rfft(c))
    put('IMD',db(np.linalg.norm(spectrum[[1000,17000,20000]])/np.linalg.norm(spectrum[[18000,19000]])))
    for fs,to in [(44100,48000),(48000,44100),(96000,44100)]:
        f,H=response(p,fs,to)
        Hdb=db(H)
        pre=str(fs)
        band=(f>=20)&(f<=20000)
        put(pre+'_flat',peak(Hdb[band]))
        put(pre+'_ripple',np.ptp(Hdb[band]))
        put(pre+'_stop',np.max(Hdb[(f>=22050)&(f<=max(fs,to)//2)]))
        put(pre+'_20k',Hdb[4000])
        put(pre+'_phase',peak(np.angle(H[band],deg=True)))
        if fs>44100:
            alias=probe(p,sine(22100,fs),'src',fs,to)[1000:1000+to,0]
            put(pre+'_alias',db(rms(alias)*np.sqrt(2)))
        np.savetxt(folder/(name+'-'+pre+'.csv'),np.c_[f,Hdb,np.angle(H,deg=True)],delimiter=',',header='Hz,dB,deg')
    impulse=np.zeros(FS);impulse[0]=1.
    h=probe(p,impulse,'eq',preset=2)
    H=np.fft.rfft(h[:,0]); phase=np.unwrap(np.angle(H))
    gd=-np.gradient(phase)*1000/(2*np.pi)
    errs=np.abs(db(H[BANDS])-DEEP)
    put('eqerr',np.max(errs));put('basserr',np.max(errs[:3]))
    put('eq_gd',peak(gd[20:20001]));put('eq_phase',np.degrees(phase[32]))
    put('t99',1000*np.searchsorted(np.cumsum(h[:,0]**2),np.sum(h[:,0]**2)*.99)/FS)
    np.savetxt(folder/(name+'-eq.csv'),np.c_[np.arange(len(H)),db(H),np.degrees(phase),gd],delimiter=',',header='Hz,dB,deg,ms')
    # Measure steady-state bass in float PCM after EQ and protection.
    bass=timed_signal(p,.1*sine(32),preset=2)[-FS:,0]
    b=abs(np.fft.rfft(bass))
    put('bassTHD',db(np.linalg.norm(b[64:321:32])/b[32]))
    put('bassgain',db(2*b[32]/FS/.1))
    # A true peak greater than the sample peak. Preserve both edges.
    tp_in=np.r_[np.zeros(4410),np.tile([.98,.98,-.98,-.98],FS//2),np.zeros(4410)]
    limited=timed_signal(p,tp_in)[:,0]
    put('sample',db(peak(limited)))
    put('tp',tp(limited))
    put('tpsteady',db(peak(limited[FS:FS+4000])*np.sqrt(2)))
    put('clips',np.count_nonzero(np.abs(limited)>=1))
    np.savetxt(folder/(name+'-peak.csv'),limited[4346:4602],delimiter=',',header='PCM')
    # Native-rate nulls include protection and a float32 sink, aligned by delay.
    rng=np.random.default_rng(108)
    for bits in [16,24]:
        pcm=rng.integers(-(2**(bits-1)),2**(bits-1),(FS,2))/2**(bits-1)
        for tag,level in [('full',1),('safe',.25)]:
            v=pcm*level
            if tag=='safe':v=np.round(v*2**(bits-1))/2**(bits-1)
            diff=timed_signal(p,v)-v
            put(f'null{bits}_{tag}',np.count_nonzero(diff))
            put(f'max{bits}_{tag}',peak(diff))
        put(f'eqnull{bits}',np.count_nonzero(probe(p,pcm,'eq')-pcm))
    native=np.r_[np.zeros(2000),.5,np.zeros(2000)]
    q=probe(p,native)[:,0]
    put('delay',np.argmax(q)-2000)
    put('transient',peak(timed_signal(p,native)[:,0]-native))
    put('silence',peak(timed_signal(p,np.zeros(FS))))
    dyn=np.r_[.5*sine(997,n=1),.5e-6*sine(997,n=1)]
    ret=timed_signal(p,dyn)[:,0]
    put('dynamic',db(rms(ret[:FS])/rms(ret[FS:])))
    # Known normalization factor replaces unavailable service metadata.
    meter=pyln.Meter(FS)
    t=np.arange(4*FS)/FS
    burst=.18+.54*(.5+.5*np.cos(2*np.pi*2*t))**90
    mono=np.sin(2*np.pi*997*t)*burst
    ref=np.c_[mono,mono]
    ref*=10**((-14-meter.integrated_loudness(ref))/20)
    put('ref_tp',tp(ref[:,0]))
    raw=ref*.8
    normalized=timed_signal(p,raw,mode="normalized",gain=1.25)
    put('lufs',meter.integrated_loudness(normalized))
    put('luerr',abs(m['lufs']+14))
    put('normtp',tp(normalized[:,0]))
    put('normnull',db(rms(normalized-ref)))
    put('normcrest',db(peak(normalized)/rms(normalized)))
    # Band-limited, non-musical synthetic listening sample. No auto playback.
    pink=signal.sosfilt(signal.butter(3, [28,14000],fs=FS,btype='bandpass',output='sos'),rng.normal(size=(len(t),2)),axis=0)
    sample=signal.sosfilt(signal.butter(2,120,fs=FS,output='sos'),pink,axis=0)*3+pink*.025
    sample*=signal.windows.tukey(len(t),.1)[:,None]
    sample*=.13/peak(sample)
    sf.write(folder/'probe.flac',sample,FS,subtype='PCM_24')
    sample,rate=sf.read(folder/'probe.flac')
    assert rate==FS
    for label,idx in [('dry',0),('bass',2)]:
        rendered=probe(p,sample,out=48000,preset=idx)
        measure=pyln.Meter(48000)
        rendered=rendered*10**((-36-measure.integrated_loudness(rendered))/20)
        sf.write(folder/(name+'-'+label+'.wav'),rendered,48000,subtype='FLOAT')
        put(label+'_level',measure.integrated_loudness(sf.read(folder/(name+'-'+label+'.wav'))[0]))
    (folder/(name+'.json')).write_text(json.dumps(m,indent=2))
    return m

def build_live(dest,deps):
    shutil.copyfile(HERE/'live.rs',dest/'live.rs')
    exe=dest/'live.exe'
    cpal,=deps.glob('libcpal-*.rlib')
    subprocess.run(['rustc','--edition=2024','-O','-C','codegen-units=1','-C','panic=abort','-L',f'dependency={deps}','--extern',f'cpal={cpal}',dest/'live.rs','-o',exe],check=True)
    return exe

def benchmark(players, folder):
    """Alternating pairs. One 256-frame block at 44.1 kHz lasts 5805 microseconds."""
    import psutil
    summary={}
    for mode in ['perf','perf-hot']:
        groups={key:[] for key in players}
        for run in range(10):
            for name in list(players)[::(-1 if run%2 else 1)]:
                proc=psutil.Popen([str(players[name]),mode,'44100','48000','2'],stdout=subprocess.PIPE,stdin=subprocess.PIPE)
                try:
                    time=np.array([int(proc.stdout.readline()) for _ in range(12000)])/1000
                    cpu=proc.cpu_times()
                    rss=proc.memory_info().rss
                finally:
                    proc.stdin.close()
                    proc.wait(timeout=10)
                assert proc.returncode==0
                groups[name].append([np.median(time),np.percentile(time,99),np.mean(time),
                    np.count_nonzero(time>256e6/44100),cpu.user+cpu.system,rss/1024])
                np.savetxt(folder/f'{name}-{mode}-{run}.csv',time,fmt='%.3f',header='processing_us')
        for name,rows in groups.items():
            a=np.array(rows)
            key=name+'-'+mode
            summary[key]=dict(zip(['median_us','p99_us','mean_us','late','cpu_sec','rss_KiB'],np.median(a,axis=0).tolist()))
            summary[key].update(late=int(a[:,3].sum()),cpu_core_pct=a[:,4].sum()/(12500*10*256/44100)*100)
            np.savetxt(folder/(key+'-runs.csv'),a,delimiter=',',header='median_us,p99_us,mean_us,late,cpu_sec,rss_KiB')
    (folder/'perf.json').write_text(json.dumps(summary,indent=2))
    print(summary,flush=True)

def live_test(players,folder):
    summary={}
    runs={k:[] for k in players}
    for run in range(2):
        for name in list(players)[::(-1 if run else 1)]:
            data=subprocess.check_output([players[name]],timeout=25)
            path=folder/f'{name}-live-{run}.csv'
            path.write_bytes(data)
            a=np.loadtxt(path,skiprows=1,delimiter=',')
            assert len(a)>100
            runs[name].append(a)
    for name,pairs in runs.items():
        # Keep startup periods in raw data. Only the jitter estimate excludes the first second.
        jitter=np.concatenate([np.abs(np.diff(a[:,0])/1e6-a[:-1,1]/48)[a[:-1,0]>1e9] for a in pairs])
        allrows=np.vstack(pairs)
        summary[name]=dict(callbacks=len(allrows),jitter_p99_ms=float(np.percentile(jitter,99)),
            errors=sum(int(a[-1,3]) for a in pairs),dsp_p99_us=float(np.percentile(allrows[:,2],99)/1000),
            missed=int(np.sum(allrows[:,2]/1e9>allrows[:,1]/48000)))
    (folder/'live.json').write_text(json.dumps(summary,indent=2))
    print(summary,flush=True)

if __name__=="__main__":
    import argparse
    parser=argparse.ArgumentParser()
    parser.add_argument('old',type=Path)
    parser.add_argument('new',type=Path)
    parser.add_argument('result',type=Path)
    parser.add_argument('--live-deps',type=Path,help='Optional Cargo debug/deps folder with the pinned cpal library, Windows only')
    args=parser.parse_args()
    args.result.mkdir(parents=True,exist_ok=True)
    players={}
    for name,tree in [('old',args.old),('new',args.new)]:
        players[name]=build(tree,args.result/'bin'/name)
        print(name,stats(players[name],name,args.result),flush=True)
    benchmark(players,args.result)
    if args.live_deps:
        live_test({k:build_live(p.parent,args.live_deps) for k,p in players.items()},args.result)
