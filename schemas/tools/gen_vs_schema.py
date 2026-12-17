import json, re, sys, hashlib
src, out = sys.argv[1], sys.argv[2]
raw = open(src, 'rb').read()
text = raw.decode('ascii')
keys = []  # (key, first value)
seen = set()
for line in text.split('\n'):
    code = re.split(r'#|//', line)[0]
    toks = code.split()
    if len(toks) < 2: continue
    k = toks[0]
    if k.lower() in seen: continue
    seen.add(k.lower())
    try: v = float(toks[1].rstrip('f'))
    except: continue
    keys.append((k, v))

C = [  # id, en, ar, prefixes
 ("vehicle_lights","Vehicle lights","أضواء السيارات",["car.","vehicle.","pedincar."]),
 ("sirens","Sirens","السيرينات",["car.siren","car.sirens"]),
 ("aircraft_boats","Aircraft, boats & trains","الطيارات والقوارب والقطارات",["heli.","plane.","boat.","sub.","train."]),
 ("searchlights","Searchlights","الكشافات",["helisearchlight.","defaultsearchlight.","boatsearchlight."]),
 ("traffic_lights","Traffic lights","إشارات المرور",["trafficlight."]),
 ("ped_lights","Character lights","إضاءة الشخصيات",["ped.","pedlight.","pedfpslight.","pedfootlight.","rim."]),
 ("distant_lights","Distant & LOD lights","الأضواء البعيدة",["distantlights.","lodlight.","lod.","imposter."]),
 ("sky","Sky & clouds","السماء والغيوم",["sky.","skyplane.","cloud.","cloudgen.","shadows.cloudtexture"]),
 ("weather","Rain & weather","المطر والطقس",["rain.","raincollision.","puddles.","weather.","heightreflect.","fogray."]),
 ("tonemap","Tone mapping & exposure","التدرج اللوني والتعريض",["tonemapping.","exposure.","adaptation."]),
 ("post","Bloom, lens & blur","التوهج والعدسة والضبابية",["bloom.","lensflare.","bokeh.","adaptivedof.","defaultmotionblur.","fpv."]),
 ("night","Night & emissive","الليل والإضاءة الذاتية",["dark.","emissive.","dynamic.","reflection.","lights."]),
 ("camera","Camera","الكاميرا",["cam."]),
 ("misc","Misc","متفرقات",["misc.","particles.","procobjects.","ui.","seethrough.","shadows."]),
 ("other","Other","أخرى",[]),
]
def cat(k):
    l = k.lower(); best=("other",0)
    for cid,_,_,ps in C:
        for p in ps:
            if l.startswith(p) and len(p)>best[1]: best=(cid,len(p))
    return best[0]

# Hand-written descriptions (documented community knowledge about GTA V visualsettings; "documented").
D = {
 "car.headlight.day.emissive.on": ("Glow of a car's headlight glass in daytime when on.","توهج زجاج الشمعات بالنهار وهي شغالة."),
 "car.headlight.night.emissive.on": ("Glow of headlight glass at night when on.","توهج زجاج الشمعات بالليل وهي شغالة."),
 "car.headlight.day.emissive.off": ("Headlight glass glow in daytime when off.","توهج زجاج الشمعات بالنهار وهي مطفية."),
 "car.headlight.night.emissive.off": ("Headlight glass glow at night when off.","توهج زجاج الشمعات بالليل وهي مطفية."),
 "car.sirenlight.day.emissive.on": ("Glow of siren bulbs in daytime. Very visible on police cars.","توهج لمبات السيرين بالنهار. واضح جداً على سيارات الشرطة."),
 "car.sirenlight.night.emissive.on": ("Glow of siren bulbs at night.","توهج لمبات السيرين بالليل."),
 "car.sirens.SpecularFade": ("Distance at which siren reflections on surfaces fade.","المسافة اللي يختفي عندها انعكاس السيرين على الأسطح."),
 "car.sirens.ShadowFade": ("Distance at which siren shadows fade.","المسافة اللي تختفي عندها ظلال السيرين."),
 "car.headlights.global.HeadlightIntensityMult": ("Brightness of the light cast by every car's headlights.","قوة الضوء اللي تطلعه شمعات كل السيارات."),
 "car.headlights.global.HeadlightDistMult": ("How far headlights reach.","لأي مسافة يوصل ضوء الشمعات."),
 "car.headlights.player.intensitymult": ("Extra headlight brightness for your own car.","قوة إضافية لشمعات سيارتك أنت."),
 "car.headlights.player.distmult": ("Extra headlight reach for your own car.","مدى إضافي لشمعات سيارتك أنت."),
 "car.headlights.fullbeam.IntensityMult": ("Brightness multiplier of high beams.","مضاعف قوة الضوء العالي."),
 "car.headlights.fullbeam.DistMult": ("Reach multiplier of high beams.","مضاعف مدى الضوء العالي."),
 "car.headlights.volume.intensityscale": ("Visible beam (volumetric light) of headlights.","الشعاع المرئي للشمعات في الجو."),
 "distantlights.size": ("Size of far-away city lights.","حجم أضواء المدينة البعيدة."),
 "distantlights.hourStart": ("Hour distant lights switch on.","الساعة اللي تشتغل فيها الأضواء البعيدة."),
 "distantlights.hourEnd": ("Hour distant lights switch off.","الساعة اللي تطفى فيها الأضواء البعيدة."),
 "distantlights.streetlight.HDRIntensity": ("Brightness of distant street lights.","قوة أضواء الشوارع البعيدة."),
 "distantlights.carlight.HDRIntensity": ("Brightness of distant car lights on highways.","قوة أضواء السيارات البعيدة على الخطوط."),
 "emissive.night.start.time": ("Hour building windows and signs start glowing.","الساعة اللي تبدأ فيها النوافذ واللوحات تتوهج."),
 "emissive.night.end.time": ("Hour building windows and signs stop glowing.","الساعة اللي يوقف فيها توهج النوافذ واللوحات."),
 "Tonemapping.bright.filmic.exposure": ("Overall exposure in bright scenes (day). Higher = brighter.","التعريض العام في المشاهد المضيئة (النهار). أعلى = أفتح."),
 "Tonemapping.dark.filmic.exposure": ("Overall exposure in dark scenes (night). Higher = brighter nights.","التعريض العام في المشاهد المظلمة (الليل). أعلى = ليل أفتح."),
 "Tonemapping.bright.filmic.W": ("White point by day: brightness that maps to pure white.","نقطة الأبيض بالنهار: أي سطوع يصير أبيض كامل."),
 "Tonemapping.dark.filmic.W": ("White point at night.","نقطة الأبيض بالليل."),
 "Exposure.curve.scale": ("Auto-exposure curve scale (with power and offset).","مقياس منحنى التعريض التلقائي (مع القوة والإزاحة)."),
 "Adaptation.min.step.size": ("Slowest speed of eye adaptation to light changes.","أبطأ سرعة لتكيف العين مع تغير الضوء."),
 "Adaptation.max.step.size": ("Fastest speed of eye adaptation.","أسرع سرعة لتكيف العين."),
 "Adaptation.sun.exposure.tweak": ("Exposure correction when looking at the sun.","تصحيح التعريض لما تطالع الشمس."),
 "lights.cutoff.distance": ("Distance beyond which dynamic lights are not drawn. Higher costs GPU.","المسافة اللي بعدها ما تنرسم الأضواء. أعلى = حمل أكثر على الكرت."),
 "lights.cutoff.shadow.distance": ("Distance beyond which lights stop casting shadows.","المسافة اللي بعدها الأضواء ما تسوي ظلال."),
 "rain.NumberParticles": ("Number of rain drops simulated on the GPU.","عدد قطرات المطر المحسوبة على الكرت."),
 "weather.CycleDuration": ("Seconds per weather cycle step (servers usually control weather).","ثواني كل خطوة في دورة الطقس (السيرفر غالباً يتحكم بالطقس)."),
 "sky.sun.centreStart": ("Inner edge of the sun disc.","الحافة الداخلية لقرص الشمس."),
 "sky.sun.centreEnd": ("Outer edge of the sun disc.","الحافة الخارجية لقرص الشمس."),
 "rim.lighting.main.colour.intensity": ("Strength of rim light around characters.","قوة الإضاءة الحافية حول الشخصيات."),
 "reflection.tweaks.emissive.boost": ("How bright glowing surfaces appear in reflections.","قوة الأسطح المتوهجة في الانعكاسات."),
 "cloud.speed.overall": ("Overall cloud movement speed.","سرعة حركة الغيوم العامة."),
}
SUF = {"red":("Red channel of","القناة الحمراء لـ"),"green":("Green channel of","القناة الخضراء لـ"),"blue":("Blue channel of","القناة الزرقاء لـ"),
       "alpha":("Alpha / strength of","الشفافية أو القوة لـ"),"intensity":("Intensity of","شدة"),"radius":("Radius of","نصف قطر"),
       "falloffexp":("Falloff exponent of","أس التلاشي لـ"),"falloffexponent":("Falloff exponent of","أس التلاشي لـ"),
       "innerconeangle":("Inner cone angle of","زاوية المخروط الداخلي لـ"),"outerconeangle":("Outer cone angle of","زاوية المخروط الخارجي لـ"),
       "coronahdr":("Corona (glare) brightness of","سطوع الهالة لـ"),"coronasize":("Corona (glare) size of","حجم الهالة لـ"),
       "on":("Value when on:","القيمة وهو شغال:"),"off":("Value when off:","القيمة وهو مطفي:"),"x64":("PC-only override of","قيمة خاصة بالكمبيوتر لـ")}
def human(k): return re.sub(r'([a-z])([A-Z])', r'\1 \2', k).replace('.', ' · ')
def desc(k, c):
    if k in D: return {"en":D[k][0],"ar":D[k][1]}, "documented"
    parts = k.split('.'); last = parts[-1].lower()
    parent = human('.'.join(parts[:-1])) if len(parts)>1 else human(k)
    if last in SUF:
        en, ar = SUF[last]; return {"en": f"{en} {parent}.", "ar": f"{ar} {parent}."}, "guess"
    cl = next(x for x in C if x[0]==c)
    return {"en": f"{cl[1]}: {human(k)}.", "ar": f"{cl[2]}: {human(k)}."}, "guess"
IMPACT = {"lights.cutoff.distance":"high","lights.cutoff.shadow.distance":"high","rain.NumberParticles":"medium","car.headlights.volume.intensityscale":"low"}
SAFE = {"emissive.night.start.time":(0,24),"emissive.night.end.time":(0,24),"distantlights.hourStart":(0,24),"distantlights.hourEnd":(0,24),
        "distantlights.streetLightHourStart":(0,24),"distantlights.streetLighthourEnd":(0,24),"rain.NumberParticles":(1024,65536),
        "Tonemapping.bright.filmic.exposure":(-3,3),"Tonemapping.dark.filmic.exposure":(-3,6),"lights.cutoff.distance":(100,3000)}
out_keys=[]
for k,v in keys:
    c = cat(k); d, conf = desc(k, c)
    e = {"key": k, "category": c, "description": d, "default": v, "confidence": conf}
    last = k.split('.')[-1].lower()
    if k in SAFE: e["safe_min"], e["safe_max"] = SAFE[k]
    elif last in ("red","green","blue") and 0 <= v <= 1: e["safe_min"], e["safe_max"] = 0.0, 1.0
    if k in IMPACT: e["impact"] = IMPACT[k]
    out_keys.append(e)
schema = {"version": 1, "file": "visualsettings.dat",
 "sources": [f"observed: update\\update.rpf → common/data/visualsettings.dat of GTA V Legacy 1.0.3889 on the target machine ({len(raw)} bytes, sha256 {hashlib.sha256(raw).hexdigest()[:16]}…), read-only through gtaformats",
             "documented: descriptions marked 'documented' come from public modding knowledge of these keys",
             "guess: descriptions built from the key name and every safe range derived from the shipped value (× default_safe_factor) are estimates"],
 "categories": [{"id":i,"label":{"en":en,"ar":ar},"prefixes":ps} for i,en,ar,ps in C],
 "default_safe_factor": 3.0, "keys": out_keys}
json.dump(schema, open(out,'w',encoding='utf-8',newline='\n'), ensure_ascii=False, indent=1)
from collections import Counter
print(len(out_keys), Counter(e['category'] for e in out_keys), Counter(e['confidence'] for e in out_keys))
