import json, sys
# (path, group, type, min, max, step, default, options, impact, vram, confidence, label_en, label_ar, desc_en, desc_ar, readonly)
O = lambda *pairs: [{"value": str(v), "label": {"en": en, "ar": ar}} for v, en, ar in pairs]
Q3 = O((0,"Normal","عادي"),(1,"High","عالي"),(2,"Very High","عالي جداً"))
Q4 = O((0,"Normal","عادي"),(1,"High","عالي"),(2,"Very High","عالي جداً"),(3,"Ultra","فائق"))
AA = O((0,"Off","مطفي"),(2,"2×","2×"),(4,"4×","4×"),(8,"8×","8×"))
K = []
def k(path, group, t, label, label_ar, desc, desc_ar, impact, conf, mn=None, mx=None, step=None, default=None, options=None, vram=None, readonly=False):
    d = {"path": path, "group": group, "type": t, "label": {"en": label, "ar": label_ar},
         "description": {"en": desc, "ar": desc_ar}, "impact": impact, "confidence": conf}
    if mn is not None: d["min"] = mn
    if mx is not None: d["max"] = mx
    if step is not None: d["step"] = step
    if default is not None: d["default"] = str(default)
    if options: d["options"] = options
    if vram: d["vram"] = vram
    if readonly: d["readonly"] = True
    K.append(d)
def V(conf, *pts): return {"points": [{"value": str(v), "mb": mb} for v, mb in pts], "confidence": conf}

k("version","meta","int","File version","إصدار الملف","Format version the game wrote. Do not change.","إصدار صيغة الملف، تكتبه اللعبة. لا تغيره.","none","observed",default=27,readonly=True)
k("configSource","meta","string","Config source","مصدر الإعدادات","SMC_AUTO = the game picked the settings, SMC_USER = you changed them in the menu.","SMC_AUTO = اللعبة اختارت الإعدادات، SMC_USER = أنت غيرتها من القائمة.","none","documented",readonly=True)
k("VideoCardDescription","meta","string","Graphics card","كرت الشاشة","Card the game detected. Written by the game.","الكرت اللي اكتشفته اللعبة. تكتبه اللعبة بنفسها.","none","observed",readonly=True)

g="quality"
k("graphics/TextureQuality",g,"enum","Texture quality","جودة التكسشرات","Resolution of world textures. The biggest VRAM consumer.","دقة تكسشرات العالم. أكبر مستهلك لذاكرة الكرت.","high","documented",0,2,1,2,Q3,V("guess",(0,550),(1,1100),(2,2200)))
k("graphics/ShaderQuality",g,"enum","Shader quality","جودة الشيدرات","Detail of material and lighting shaders.","تفاصيل المواد والإضاءة.","medium","documented",0,2,1,2,Q3,V("guess",(0,20),(1,40),(2,60)))
k("graphics/ShadowQuality",g,"enum","Shadow quality","جودة الظلال","Shadow map resolution.","دقة خريطة الظلال.","high","documented",0,3,1,2,O((0,"Off (file only)","مطفي (من الملف بس)"),(1,"Normal","عادي"),(2,"High","عالي"),(3,"Very High","عالي جداً")),V("guess",(1,60),(2,150),(3,330)))
k("graphics/ReflectionQuality",g,"enum","Reflection quality","جودة الانعكاسات","Resolution of reflections on cars, water and glass.","دقة الانعكاسات على السيارات والماء والزجاج.","high","documented",0,3,1,2,Q4,V("guess",(0,20),(1,40),(2,80),(3,150)))
k("graphics/ReflectionMSAA",g,"enum","Reflection MSAA","تنعيم الانعكاسات","Anti-aliasing of reflections.","تنعيم حواف الانعكاسات.","medium","documented",0,8,None,0,AA,V("guess",(0,0),(2,20),(4,40),(8,80)))
k("graphics/WaterQuality",g,"enum","Water quality","جودة الماء","Water surface detail and refraction.","تفاصيل سطح الماء والانكسار.","medium","documented",0,2,1,2,Q3)
k("graphics/ParticleQuality",g,"enum","Particle quality","جودة الجزيئات","Smoke, sparks, explosions.","الدخان والشرار والانفجارات.","medium","documented",0,2,1,2,Q3,V("guess",(0,40),(1,80),(2,120)))
k("graphics/GrassQuality",g,"enum","Grass quality","جودة العشب","Grass density and its shadows. Ultra is very heavy outside the city.","كثافة العشب وظلاله. الفائق ثقيل جداً برا المدينة.","very_high","documented",0,3,1,2,Q4)
k("graphics/PostFX",g,"enum","Post FX","المؤثرات اللاحقة","Bloom, motion blur and other screen effects.","التوهج والضبابية ومؤثرات الشاشة.","medium","documented",0,3,1,2,Q4,V("guess",(0,40),(1,60),(2,90),(3,120)))
k("graphics/Tessellation",g,"enum","Tessellation","التقسيم الهندسي","Extra geometry on trees and terrain (DX11 only).","تفاصيل هندسية إضافية للأشجار والأرض (DX11 بس).","medium","documented",0,3,1,2,O((0,"Off","مطفي"),(1,"Normal","عادي"),(2,"High","عالي"),(3,"Very High","عالي جداً")))
k("graphics/SSAO",g,"enum","Ambient occlusion","الإظلال المحيطي","Soft contact shadows in corners.","ظلال خفيفة في الزوايا ونقاط التلامس.","medium","documented",0,2,1,1,O((0,"Off","مطفي"),(1,"Normal","عادي"),(2,"High","عالي")))
k("graphics/AnisotropicFiltering",g,"enum","Anisotropic filtering","الفلترة المتباينة","Sharpness of textures seen at an angle. Cheap on modern cards.","وضوح التكسشرات من زاوية مائلة. خفيفة على الكروت الحديثة.","low","documented",0,16,None,16,O((0,"Off","مطفي"),(2,"2×","2×"),(4,"4×","4×"),(8,"8×","8×"),(16,"16×","16×")))
k("graphics/DX_Version",g,"enum","DirectX version","نسخة DirectX","FiveM needs DirectX 11 for most features.","FiveM يحتاج DirectX 11 لأغلب المزايا.","low","documented",0,2,1,2,O((0,"DirectX 10","DirectX 10"),(1,"DirectX 10.1","DirectX 10.1"),(2,"DirectX 11","DirectX 11")))

g="aa"
k("graphics/FXAA_Enabled",g,"bool","FXAA","FXAA","Cheap post-process anti-aliasing; slightly blurs the image.","تنعيم خفيف بعد المعالجة، يغبش الصورة شوي.","low","documented",default="true")
k("graphics/MSAA",g,"enum","MSAA","MSAA","Hardware anti-aliasing. Very heavy on VRAM and FPS.","تنعيم الحواف بالكرت. ثقيل جداً على الذاكرة والأداء.","very_high","documented",0,8,None,0,AA,V("guess",(0,0),(2,250),(4,500),(8,1000)))
k("graphics/MSAAFragments",g,"int","MSAA fragments","أجزاء MSAA","Internal MSAA setting (coverage samples). Written by the game.","إعداد داخلي لـ MSAA، تكتبه اللعبة.","low","guess",0,16,1,0,readonly=True)
k("graphics/MSAAQuality",g,"int","MSAA quality","جودة MSAA","Internal MSAA quality level. Written by the game.","مستوى جودة MSAA الداخلي، تكتبه اللعبة.","low","guess",0,16,1,0,readonly=True)
k("graphics/TXAA_Enabled",g,"bool","NVIDIA TXAA","NVIDIA TXAA","Temporal AA, NVIDIA only, needs MSAA.","تنعيم زمني لكروت NVIDIA بس، يحتاج MSAA.","medium","documented",default="false")
k("graphics/Shader_SSA",g,"bool","Shader SSA","Shader SSA","Sub-sample alpha anti-aliasing for foliage and fences.","تنعيم حواف الأوراق والأسوار.","low","guess",default="true")
k("graphics/SamplingMode",g,"enum","Frame scaling","تحجيم الإطار","Render resolution relative to the screen. Below 1× = faster and blurrier, above = sharper and much heavier.","دقة الرسم مقارنة بالشاشة. أقل من 1× أسرع وأغبش، وأعلى أوضح وأثقل بكثير.","very_high","guess",0,9,1,0,O((0,"Off (1×)","مطفي (1×)"),(1,"1/2","1/2"),(2,"2/3","2/3"),(3,"3/4","3/4"),(4,"5/6","5/6"),(5,"5/4","5/4"),(6,"3/2","3/2"),(7,"7/4","7/4"),(8,"2/1","2/1"),(9,"5/2","5/2")))

g="shadows"
k("graphics/Shadow_SoftShadows",g,"enum","Soft shadows","نعومة الظلال","Shadow edge filtering. NVIDIA PCSS / AMD CHS are the heaviest.","نعومة حواف الظلال. NVIDIA PCSS و AMD CHS الأثقل.","medium","documented",0,5,1,1,O((0,"Sharp","حادة"),(1,"Soft","ناعمة"),(2,"Softer","أنعم"),(3,"Softest","الأنعم"),(4,"AMD CHS","AMD CHS"),(5,"NVIDIA PCSS","NVIDIA PCSS")))
k("graphics/UltraShadows_Enabled",g,"bool","High resolution shadows","ظلال عالية الدقة","Doubles shadow map resolution. Heavy.","يضاعف دقة الظلال. ثقيل.","high","documented",default="false",vram=V("guess",("false",0),("true",250)))
k("graphics/Shadow_ParticleShadows",g,"bool","Particle shadows","ظلال الجزيئات","Smoke and particles cast shadows.","الدخان والجزيئات تسوي ظلال.","low","documented",default="true")
k("graphics/Shadow_LongShadows",g,"bool","Long shadows","الظلال الطويلة","Longer shadows at sunrise and sunset.","ظلال أطول وقت الشروق والغروب.","low","documented",default="false")
k("graphics/Shadow_Distance",g,"float","Extended shadow distance","مدى الظلال الممتد","How far shadows are drawn. Higher = more CPU and GPU.","لأي مسافة تنرسم الظلال. أعلى = حمل أكثر على المعالج والكرت.","medium","guess",1.0,2.0,0.1,"1.000000")
k("graphics/Shadow_SplitZStart",g,"float","Shadow cascade start","بداية طبقات الظل","Internal cascade split. Leave unless you know it.","تقسيم داخلي لطبقات الظل. خله إلا إذا تعرفه.","low","guess",0.0,1.0,0.01,"0.930000")
k("graphics/Shadow_SplitZEnd",g,"float","Shadow cascade end","نهاية طبقات الظل","Internal cascade split. Leave unless you know it.","تقسيم داخلي لطبقات الظل. خله إلا إذا تعرفه.","low","guess",0.0,1.0,0.01,"0.890000")
k("graphics/Shadow_aircraftExpWeight",g,"float","Aircraft shadow weight","وزن ظل الطيارات","Internal shadow weighting while flying.","وزن داخلي للظل أثناء الطيران.","low","guess",0.0,1.0,0.01,"0.990000")
k("graphics/Shadow_DisableScreenSizeCheck",g,"bool","Disable shadow size check","تعطيل فحص حجم الظل","Draw shadows of very small objects too. Costs CPU.","يرسم ظلال الأشياء الصغيرة جداً. يكلف المعالج.","low","guess",default="false")
k("graphics/Reflection_MipBlur",g,"bool","Reflection mip blur","تنعيم الانعكاسات","Blurs distant reflections.","يغبش الانعكاسات البعيدة.","low","documented",default="true")
k("graphics/Lighting_FogVolumes",g,"bool","Fog volumes","أحجام الضباب","Volumetric light in fog.","ضوء حجمي داخل الضباب.","low","documented",default="true")

g="distance"
k("graphics/LodScale",g,"float","Distance scaling","مدى الرسم","How far detailed objects are drawn. CPU heavy in busy servers.","لأي مسافة تنرسم الأشياء بالتفاصيل. ثقيل على المعالج في السيرفرات الزحمة.","high","documented",0.0,1.0,0.05,"1.000000")
k("graphics/MaxLodScale",g,"float","Extended distance scaling","مدى الرسم الممتد","Extra draw distance beyond the normal slider. Very heavy.","مدى رسم إضافي فوق الطبيعي. ثقيل جداً.","very_high","documented",0.0,1.0,0.05,"0.000000")
k("graphics/PedLodBias",g,"float","Ped detail distance","مدى تفاصيل الشخصيات","Detail of distant characters (not in the game menu).","تفاصيل الشخصيات البعيدة (مو موجود في قائمة اللعبة).","medium","guess",0.0,1.0,0.05,"0.200000")
k("graphics/VehicleLodBias",g,"float","Vehicle detail distance","مدى تفاصيل السيارات","Detail of distant vehicles (not in the game menu).","تفاصيل السيارات البعيدة (مو موجود في قائمة اللعبة).","medium","guess",0.0,1.0,0.05,"0.000000")
k("graphics/HdStreamingInFlight",g,"bool","HD streaming while flying","تحميل عالي الدقة أثناء الطيران","Loads high detail while flying fast. Causes stutter on slow disks.","يحمل التفاصيل العالية وأنت تطير بسرعة. يسبب تقطيع مع الأقراص البطيئة.","medium","documented",default="false")
k("graphics/CityDensity",g,"float","Population density","كثافة السكان","Number of NPCs and cars. FiveM servers usually control it themselves.","عدد الناس والسيارات. سيرفرات FiveM غالباً تتحكم فيه.","medium","documented",0.0,1.0,0.05,"1.000000")
k("graphics/PedVarietyMultiplier",g,"float","Population variety","تنوع الشخصيات","Different ped models loaded at once. Uses VRAM.","عدد موديلات الشخصيات المحملة. يستهلك ذاكرة الكرت.","medium","documented",0.0,1.0,0.05,"1.000000")
k("graphics/VehicleVarietyMultiplier",g,"float","Vehicle variety","تنوع السيارات","Different vehicle models loaded at once. Uses VRAM.","عدد موديلات السيارات المحملة. يستهلك ذاكرة الكرت.","medium","documented",0.0,1.0,0.05,"1.000000")

g="camera"
k("graphics/DoF",g,"bool","Depth of field","عمق المجال","Background blur in cutscenes and aiming.","تغبيش الخلفية في المشاهد والتصويب.","low","documented",default="false")
k("graphics/MotionBlurStrength",g,"float","Motion blur","ضبابية الحركة","Blur while moving fast.","ضبابية أثناء الحركة السريعة.","low","documented",0.0,1.0,0.05,"0.000000")

g="display"
k("video/ScreenWidth",g,"int","Width","العرض","Render width in pixels.","عرض الشاشة بالبكسل.","very_high","observed",640,7680,1,"1920")
k("video/ScreenHeight",g,"int","Height","الارتفاع","Render height in pixels.","ارتفاع الشاشة بالبكسل.","very_high","observed",480,4320,1,"1080")
k("video/RefreshRate",g,"int","Refresh rate","معدل التحديث","Monitor refresh rate in Hz.","معدل تحديث الشاشة بالهرتز.","none","observed",24,500,1,"60")
k("video/Windowed",g,"enum","Screen mode","وضع الشاشة","Borderless is the most stable with FiveM overlays.","بدون حدود هو الأكثر ثباتاً مع واجهات FiveM.","low","documented",0,2,1,0,O((0,"Fullscreen","ملء الشاشة"),(1,"Windowed","نافذة"),(2,"Borderless","بدون حدود")))
k("video/VSync",g,"enum","VSync","المزامنة العمودية","Locks FPS to the monitor. Adds input delay.","يقفل الإطارات على معدل الشاشة. يزيد التأخير.","medium","documented",0,2,1,0,O((0,"Off","مطفي"),(1,"On","شغال"),(2,"Half","نص")))
k("video/AspectRatio",g,"enum","Aspect ratio","نسبة العرض","Auto matches the screen.","التلقائي يطابق الشاشة.","none","guess",0,5,1,0,O((0,"Auto","تلقائي"),(1,"3:2","3:2"),(2,"4:3","4:3"),(3,"5:3","5:3"),(4,"5:4","5:4"),(5,"16:9","16:9")))
k("video/PauseOnFocusLoss",g,"enum","Pause on focus loss","إيقاف عند فقد التركيز","Pause the game when you Alt+Tab.","يوقف اللعبة لما تسوي Alt+Tab.","none","documented",0,1,1,1,O((0,"No","لا"),(1,"Yes","نعم")))
k("video/AdapterIndex",g,"int","Graphics adapter","كرت الرسم","Which GPU renders the game (0 = first).","أي كرت يرسم اللعبة (0 = الأول).","none","documented",0,8,1,"0")
k("video/OutputIndex",g,"int","Monitor","الشاشة","Which monitor shows the game (0 = first).","أي شاشة تعرض اللعبة (0 = الأولى).","none","documented",0,8,1,"0")
k("video/Stereo",g,"enum","Stereo 3D","ثلاثي الأبعاد","NVIDIA 3D Vision. Leave off.","NVIDIA 3D Vision. خله مطفي.","none","documented",0,1,1,0,O((0,"Off","مطفي"),(1,"On","شغال")))
k("video/Convergence",g,"float","Stereo convergence","تقارب الـ 3D","Only used with Stereo 3D.","يستخدم مع الـ 3D بس.","none","documented",0.0,1.0,0.05,"0.100000")
k("video/Separation",g,"float","Stereo separation","فصل الـ 3D","Only used with Stereo 3D.","يستخدم مع الـ 3D بس.","none","documented",0.0,1.0,0.05,"1.000000")

g="audio"
k("audio/Audio3d",g,"bool","3D audio","صوت ثلاثي الأبعاد","Positional audio for headphones.","صوت محيطي للسماعات.","low","documented",default="false")

g="system"
k("system/numBytesPerReplayBlock",g,"int","Replay block size","حجم كتلة الإعادة","Rockstar Editor buffer. Bigger = more RAM.","ذاكرة محرر روكستار. أكبر = رام أكثر.","low","observed",1000000,50000000,1000000,"9000000")
k("system/numReplayBlocks",g,"int","Replay blocks","عدد كتل الإعادة","Rockstar Editor buffer count.","عدد كتل ذاكرة محرر روكستار.","low","observed",1,100,1,"30")
k("system/maxSizeOfStreamingReplay",g,"int","Streaming replay size (MB)","حجم الإعادة (ميقا)","Rockstar Editor streaming memory.","ذاكرة البث لمحرر روكستار.","low","observed",64,4096,64,"1024")
k("system/maxFileStoreSize",g,"int","Replay file store (KB)","مخزن الإعادة","Rockstar Editor file store.","مخزن ملفات محرر روكستار.","none","observed",1024,1048576,1024,"65536")

groups = [
 ("quality","Quality","الجودة"),("aa","Anti-aliasing","التنعيم"),("shadows","Shadows & lighting","الظلال والإضاءة"),
 ("distance","Distance & population","المدى والسكان"),("camera","Camera effects","مؤثرات الكاميرا"),("display","Display","الشاشة"),
 ("audio","Audio","الصوت"),("system","Replay & memory","الإعادة والذاكرة"),("meta","File","الملف")]
schema = {"version": 1, "file": "gta5_settings.xml",
  "sources": [
    "observed: %APPDATA%\\CitizenFX\\gta5_settings.xml on the target machine (version 27, 2026-12-17)",
    "documented: GTA V PC graphics menu ↔ settings.xml mapping (public community documentation)",
    "guess: ranges and VRAM estimates not verified on this machine; shown as estimates in the UI"],
  "groups": [{"id": i, "label": {"en": en, "ar": ar}} for i, en, ar in groups], "keys": K}
json.dump(schema, open(sys.argv[1], "w", encoding="utf-8", newline="\n"), ensure_ascii=False, indent=1)
print(len(K))
