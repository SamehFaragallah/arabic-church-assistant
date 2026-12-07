/* The app's own words in Arabic (6 Dec 2026). The pages are written in English; with Arabic chosen (the welcome at the
   first start, or Settings → Language) the server marks <html data-ui="ar"> and this file swaps every English title,
   button, note, tooltip and placeholder for its Arabic, also in what the pages add later (cards, lists, notices).
   Only whole UI strings are in the list, so verses, songs and what was heard are left as they are. A page that is not
   from the app (the viewer on a visitor's phone) marks <html data-ui="auto"> and follows the phone's language. */
(function () {
  const root = document.documentElement;
  let lang = root.dataset.ui === 'ar' || (root.dataset.ui === 'auto' && /^ar\b/i.test(navigator.language || '')) ? 'ar' : 'en';

  // English (as written in the pages) <TAB> Arabic
  const PAIRS = `
Arabic Church Assistant — Settings	Arabic Church Assistant — الإعدادات
Arabic Church Assistant — Remote	Arabic Church Assistant — الريموت
Start or stop listening (L)	ابدأ أو أوقف الاستماع (L)
Sound level: it moves when someone speaks	مستوى الصوت: يتحرك عندما يتكلم أحد
What it listens to	ماذا يسمع
Language	اللغة
What goes on screen without a click	ما يظهر على الشاشة بدون ضغط
How early the next slide goes up	متى تظهر الشريحة التالية
Hold (H): nothing goes on screen by itself	انتظار (H): لا شيء يظهر على الشاشة وحده
Search songs, the Bible and YouTube	ابحث في الترانيم والكتاب المقدس ويوتيوب
Ctrl+K or / from anywhere	Ctrl+K أو / من أي مكان
Search results	نتائج البحث
Open the display on the projector	افتح العرض على الداتا شو
Settings	الإعدادات
Where in the recording	المكان في التسجيل
Drag to jump in the recording	اسحب للانتقال في التسجيل
Views	الأقسام
Transcript	ما يُسمع
The speech engine	محرك الكلام
اكتب جملة للتجربة · type a sentence to test	اكتب جملة للتجربة
Type a sentence to test	اكتب جملة للتجربة
Detected	ما وُجد
Find a verse: يوحنا ٣ ١٦ · John 3:16 · or its words	ابحث عن آية: يوحنا ٣ ١٦ · أو كلماتها
Find a verse	ابحث عن آية
Bible	الكتاب المقدس
Find a book… سفر · John	ابحث عن سفر…
Find a book	ابحث عن سفر
Find a song	ابحث عن ترنيمة
Add a newer copy of the song database	أضف نسخة أحدث من قاعدة الترانيم
A song's name or words: اشتياق	اسم الترنيمة أو كلماتها: اشتياق
Search the songs	ابحث في الترانيم
The song	الترنيمة
Find it on YouTube by its name and «كلمه ولحن»	ابحث عنها في يوتيوب باسمها و«كلمه ولحن»
Videos	الفيديوهات
Where to look	أين تبحث
Notice when a title from our playlists is said	انتبه عندما يُقال اسم من قوائمنا
Paste a YouTube playlist, video or channel link	الصق رابط قائمة أو فيديو أو قناة على يوتيوب
A YouTube link	رابط يوتيوب
Its titles are listened for, and a hymn plays when it is announced	يُنتبه لأسمائها، وتُشغَّل الترنيمة عند إعلانها
Searched when a hymn is not in our playlists. Never plays by itself.	يُبحث فيها عندما لا تكون الترنيمة في قوائمنا. لا تُشغَّل وحدها.
Search YouTube: a hymn's name, ترنيمة…	ابحث في يوتيوب: اسم ترنيمة…
Search	بحث
Images	الصور
What to show	ماذا تعرض
How much of the picture	كم من الصورة
Drag to choose the part that goes on screen	اسحب لاختيار الجزء الذي يظهر
Zoom out	تصغير
Zoom	تكبير
Zoom in	تكبير
Save the part in the frame as a new picture	احفظ الجزء الذي في الإطار كصورة جديدة
Plan	الترتيب
One per line: يوحنا ٣: ١٦ · رومية ٨: ٢٨-٣٠ · John 14:6 · or a hymn title	واحد في كل سطر: يوحنا ٣: ١٦ · رومية ٨: ٢٨-٣٠ · أو اسم ترنيمة
History	السجل
Which service	أي خدمة
Save this service's verses and transcript as a text file	احفظ آيات هذه الخدمة وما سُمع في ملف نصي
Open the folder with all the services	افتح مجلد كل الخدمات
On screen	على الشاشة
Display preview	معاينة العرض
Video position	مكان الفيديو
Drag to go to another part of the video	اسحب للانتقال لجزء آخر من الفيديو
Back 10 seconds	رجوع ١٠ ثوانٍ
Forward 10 seconds	تقديم ١٠ ثوانٍ
Mute / unmute the video	كتم / تشغيل صوت الفيديو
Volume	الصوت
Video volume	صوت الفيديو
The slide before (←)	الشريحة السابقة (←)
The next slide (→)	الشريحة التالية (→)
All the slides of this song	كل شرائح هذه الترنيمة
Zoom out (−)	تصغير (−)
Zoom in (+)	تكبير (+)
The whole picture (0)	الصورة كلها (0)
Previous verse (←)	الآية السابقة (←)
Next verse (→)	الآية التالية (→)
Back to what was on screen before (Backspace)	رجوع لما كان على الشاشة (Backspace)
Clear the screen (Esc)	امسح الشاشة (Esc)
Title (optional): إعلانات · Announcements	العنوان (اختياري): إعلانات
Title	العنوان
The message: a sermon title, prayer points, an announcement…	الرسالة: عنوان عظة، طلبات صلاة، إعلان…
Message	الرسالة
Layout	الشكل
Background	الخلفية
The link	الرابط
Click to select, then copy	اضغط للتحديد، ثم انسخ
Dismiss	إغلاق
Its words on the screen, a slide at a time	كلماتها على الشاشة، شريحة شريحة
Look for it on YouTube, with «كلمه ولحن» (Videos)	ابحث عنها في يوتيوب مع «كلمه ولحن» (الفيديوهات)
Never put this verse up by itself when it is quoted	لا تعرض هذه الآية وحدها عندما تُقتبس
Add to the service plan	أضف إلى ترتيب الخدمة
Start listening	ابدأ الاستماع
Stop listening	أوقف الاستماع
AR+EN	ع+EN
Listen to	استمع إلى
Microphone	الميكروفون
Arabic + English	عربي + إنجليزي
The pastor's microphone, this PC's own sound, or a recording to test with	ميكروفون القس، أو صوت هذا الكمبيوتر، أو تسجيل للتجربة
Arabic	عربي
English	إنجليزي
Speech recognition:	التعرف على الكلام:
change in Settings	غيّره من الإعدادات
Automatic	تلقائي
References	الشواهد
A verse named aloud, «يوحنا ٣: ١٦», goes up	آية يُذكر شاهدها، «يوحنا ٣: ١٦»، تظهر
Clear quotes	الاقتباسات الواضحة
A clear quote of a verse goes up	اقتباس واضح لآية يظهر
Look for quotes	ابحث عن الاقتباسات
Quoted verses are found and listed	الآيات المقتبسة تُوجد وتُعرض في القائمة
Follow the reading	تابع القراءة
The next verse goes up as it is read	الآية التالية تظهر عند قراءتها
Follow the song	تابع الترنيمة
The slide being sung goes up	الشريحة التي تُرنَّم تظهر
Next slide	الشريحة التالية
Announced hymns	الترانيم المُعلنة
A hymn from our playlists plays when it is announced	ترنيمة من قوائمنا تُشغَّل عند إعلانها
Hold stops all of these until it is turned off.	الانتظار يوقف كل هذا حتى تُطفئه.
Hold	انتظار
move	تنقّل
show or play	اعرض أو شغّل
close	إغلاق
A reference like «يوحنا ٣ ١٦» or «John 3:16» goes straight to the verse	شاهد مثل «يوحنا ٣ ١٦» يذهب مباشرة للآية
Projector	الداتا شو
Pause	إيقاف مؤقت
Stop test	أوقف التجربة
Live	مباشر
Lyrics	الكلمات
Made by	صنعه
Loading…	جارٍ التحميل…
Clear	امسح
Press	اضغط
. What is said shows here.	. ما يُقال يظهر هنا.
To test: the microphone menu →	للتجربة: قائمة الميكروفون ←
Test with a recording or video…	جرّب بتسجيل أو فيديو…
, or type a sentence below.	، أو اكتب جملة بالأسفل.
Send	إرسال
Verses and hymns show up here as they are said.	الآيات والترانيم تظهر هنا عندما تُقال. زر
puts one on screen.	يضعها على الشاشة.
Show	اعرض
or	أو
Play	شغّل
Went on screen by itself	ظهرت على الشاشة وحدها
Not on screen	ليست على الشاشة
Song database…	قاعدة الترانيم…
Add the song database:	أضف قاعدة الترانيم:
, or a newer	، أو ملف أحدث:
file.	.
Choose the song database…	اختر قاعدة الترانيم…
No song chosen	لم تُختر ترنيمة
YouTube: كلمه ولحن	يوتيوب: كلمه ولحن
Show from the start	اعرض من البداية
Choose a song on the left, then click a slide to show it.	اختر ترنيمة من اليسار، ثم اضغط شريحة لعرضها.
move between slides.	للتنقل بين الشرائح.
YouTube	يوتيوب
Our playlists	قوائمنا
Video database	قاعدة الفيديوهات
Listen for our playlists' titles	انتبه لأسماء قوائمنا
Playlists and channels	القوائم والقنوات
Add to our playlists	أضف إلى قوائمنا
Add to the video database	أضف إلى قاعدة الفيديوهات
Just mentioned	ذُكرت الآن
Upload	رفع
Drop pictures here, paste one (	أسقط الصور هنا، أو الصق واحدة (
), or	)، أو
choose files	اختر ملفات
PNG, JPG, GIF or WebP. Kept on this PC.	صور PNG أو JPG أو GIF أو WebP. تُحفظ على هذا الكمبيوتر.
No picture chosen	لم تُختر صورة
Whole picture	الصورة كلها
Part of it	جزء منها
Press a picture to show it. Zoom and drag to show a part;	اضغط صورة لعرضها. كبّر واسحب لعرض جزء منها؛
Crop	قص
saves that part.	يحفظ هذا الجزء.
Show on screen	اعرض على الشاشة
List the service's verses and hymns. Click one to show it;	اكتب آيات الخدمة وترانيمها. اضغط واحدة لعرضها؛
Next in plan	التالي في الترتيب
) goes down the list.	) ينزل في القائمة.
Add to plan	أضف للترتيب
Clear the plan	امسح الترتيب
Save as text…	احفظ كنص…
Open folder	افتح المجلد
Nothing showing	لا شيء معروض
Restart	من البداية
Mute	كتم
Unmute	تشغيل الصوت
Stop video	أوقف الفيديو
Previous slide	الشريحة السابقة
See all the slides	كل الشرائح
Zoom −	تصغير −
Zoom +	تكبير +
Whole	كلها
The arrow keys move the zoomed part while the picture is up.	الأسهم تحرك الجزء المكبّر أثناء عرض الصورة.
Prev	السابق
Next	التالي
Back	رجوع
Put a message on screen	اعرض رسالة على الشاشة
Display links: OBS, another PC	روابط العرض: OBS، كمبيوتر آخر
The look comes from	الشكل يأتي من
. A link made here changes it for one screen only, like a lower third in OBS.	. الرابط المصنوع هنا يغيّره لشاشة واحدة فقط، مثل الثلث السفلي في OBS.
Layout: from Settings	الشكل: من الإعدادات
Full screen	ملء الشاشة
Lower third	الثلث السفلي
Background: from Settings	الخلفية: من الإعدادات
Dark	داكن
Black	أسود
Light	فاتح
Transparent	شفاف
Green screen	شاشة خضراء
show newest	أحدث آية
verse	آية
back	رجوع
clear	امسح
hold	انتظار
listen	استماع
next in plan	التالي في الترتيب
search	بحث
Song heard	ترنيمة سُمعت
Looking for its video…	جارٍ البحث عن الفيديو…
Other videos	فيديوهات أخرى
Open in Lyrics	افتح في الكلمات
Hymn announced	ترنيمة أُعلنت
Search YouTube for it	ابحث عنها في يوتيوب
Hymn	ترنيمة
Song	ترنيمة
Picture	صورة
Open on YouTube	افتح في يوتيوب
Card only	بطاقة فقط
Mentioned	ذُكرت
Same chapter	نفس الأصحاح
Quoted	اقتباس
Next verse	الآية التالية
Previous verse	الآية السابقة
Read on	متابعة القراءة
Set prayer	صلاة ثابتة
not sure	غير مؤكد
in the plan	في الترتيب
Not sure of the place	المكان غير مؤكد
Click a verse to show it. Shift+click a second verse for a passage.	اضغط آية لعرضها. اضغط Shift مع آية ثانية لعرض فقرة.
Getting the songs ready: a few seconds…	تجهيز الترانيم: ثوانٍ قليلة…
Show it again	اعرضها مرة أخرى
Show it again, whole	اعرضها كاملة مرة أخرى
Open it in Lyrics	افتحها في الكلمات
Show the words	اعرض الكلمات
Play it on screen	شغّلها على الشاشة
Play this video on screen	شغّل هذا الفيديو على الشاشة
On screen, zoomed in	على الشاشة، مكبّرة
Just cropped	قُصّت الآن
All of it shows	تظهر كلها
This part shows	يظهر هذا الجزء
the chorus	القرار
Take this list out of the video database	أخرج هذه القائمة من قاعدة الفيديوهات
The video database has it	موجودة في قاعدة الفيديوهات
Remove this playlist	احذف هذه القائمة
+ Our playlists	+ قوائمنا
by itself: its title was said	وحدها: قيل اسمها
by itself: reference heard	وحدها: سُمع الشاهد
by itself: verse number heard	وحدها: سُمع رقم الآية
by itself: quote heard	وحدها: سُمع الاقتباس
by itself: quote heard (with the verses before it)	وحدها: سُمع الاقتباس (مع الآيات قبله)
by itself: set prayer	وحدها: صلاة ثابتة
by itself: “next verse” said	وحدها: قيل «الآية التالية»
by itself: “previous verse” said	وحدها: قيل «الآية السابقة»
by itself: followed the reading	وحدها: مع القراءة
by itself: followed the reading (verse ended)	وحدها: مع القراءة (انتهت الآية)
by itself: the reading stopped, back one verse	وحدها: توقفت القراءة، رجوع آية
by itself: chapter announced, opening words heard	وحدها: أُعلن الأصحاح وسُمعت بدايته
operator: a card	المشغّل: بطاقة
operator: Bible tab	المشغّل: الكتاب المقدس
operator: search	المشغّل: بحث
operator: plan	المشغّل: الترتيب
phone remote	ريموت الموبايل
operator: next / previous	المشغّل: التالي / السابق
operator: Enter	المشغّل: Enter
operator: transcript	المشغّل: ما يُسمع
operator: history	المشغّل: السجل
operator	المشغّل
the video ended	انتهى الفيديو
— screen cleared	— مُسحت الشاشة
graphics card	كارت الشاشة
processor	المعالج
online	أونلاين
listening	يستمع
not installed	غير مُثبّت
stopped	متوقف
starting…	يبدأ…
connecting…	يتصل…
loading the model…	تحميل النموذج…
ready	جاهز
problem	مشكلة
no speech model	لا يوجد نموذج كلام
recording	يسجّل
Van Dyke (with tashkeel)	فاندايك (بالتشكيل)
Van Dyke	فاندايك
preparing quote search…	تجهيز البحث في الاقتباسات…
preparing English quotes…	تجهيز الاقتباسات الإنجليزية…
an online service	خدمة أونلاين
the model on this PC (graphics card)	النموذج على هذا الكمبيوتر (كارت الشاشة)
the model on this PC (processor)	النموذج على هذا الكمبيوتر (المعالج)
Bible not loaded	الكتاب المقدس لم يُحمَّل
Loading the Bible…	تحميل الكتاب المقدس…
Hold is on.	الانتظار شغّال.
Verses are still found and listed, but nothing goes on screen by itself.	الآيات ما زالت تُوجد وتُعرض في القائمة، لكن لا شيء يظهر على الشاشة وحده.
Turn Hold off	أطفئ الانتظار
Display opened. Double-click it (or press F11) for full screen.	فُتح العرض. اضغطه مرتين (أو F11) لملء الشاشة.
Nothing to go back to.	لا يوجد ما نرجع إليه.
Finished the recording.	انتهى التسجيل.
The display window was blocked. Click	نافذة العرض مُنعت. اضغط
Open display	افتح العرض
again.	مرة أخرى.
Search settings	ابحث في الإعدادات
Hugging Face token	رمز Hugging Face
API key	مفتاح API
Search: NIV, King James, New Living…	ابحث: NIV، King James، New Living…
Search the translations	ابحث في الترجمات
English translations	الترجمات الإنجليزية
ESV API key	مفتاح ESV
API.Bible key	مفتاح API.Bible
Paste a YouTube playlist (or single video) link	الصق رابط قائمة يوتيوب (أو فيديو واحد)
QR code for the phone remote	رمز QR لريموت الموبايل
A new address: the old link stops working	عنوان جديد: الرابط القديم يتوقف
What happened, or what would help?	ماذا حدث، أو ماذا يساعد؟
Your email, for an answer	بريدك الإلكتروني، للرد
Changes save by themselves	التغييرات تُحفظ وحدها
← Back to the console	رجوع للبرنامج
Fold all	اطوِ الكل
Menus and help	القوائم والشرح
Listening	الاستماع
Speech engine	محرك الكلام
Restart it	أعد تشغيله
Show its log	اعرض سجله
Speech recognition	التعرف على الكلام
Free · online · needs Google Chrome	مجاني · أونلاين · يحتاج Google Chrome
On this PC	على هذا الكمبيوتر
Free · offline · needs an NVIDIA card (6 GB), Intel Arc or a fast processor · 7 GB download	مجاني · بدون إنترنت · يحتاج كارت NVIDIA (6 جيجا) أو Intel Arc أو معالج سريع · تحميل 7 جيجا
This PC's model when it is installed and the graphics are good enough, otherwise Google	نموذج هذا الكمبيوتر إذا كان مُثبّتاً وكارت الشاشة كافياً، وإلا Google
Paid, about $0.12 an hour · online · Arabic and English, also mixed	مدفوع، حوالي ١٢ سنتاً في الساعة · أونلاين · عربي وإنجليزي، ومختلط أيضاً
The model is free, but Hugging Face asks for a sign-in: 1. make an account at	النموذج مجاني، لكن Hugging Face يطلب تسجيل دخول: ١. اعمل حساباً على
; 2. accept the terms on	؛ ٢. وافق على الشروط في
the model's page	صفحة النموذج
; 3. make a	؛ ٣. اعمل رمز
token at	على
and paste it here.	والصقه هنا.
Save and download	احفظ ونزّل
Download it now	نزّله الآن
Stop the download	أوقف التنزيل
✓ Key saved on this PC	✓ المفتاح محفوظ على هذا الكمبيوتر
Change key	غيّر المفتاح
Save key	احفظ المفتاح
Tell it the Bible book names and hymn titles	علّمه أسماء الأسفار وأسماء الترانيم
About a third of a cent each time listening starts.	حوالي ثلث سنت كل مرة يبدأ الاستماع.
Google and Soniox need internet. If they stop answering, the model on this PC takes over when it is installed.	يحتاج Google وSoniox إلى إنترنت. إذا توقفا، يكمل نموذج هذا الكمبيوتر إذا كان مُثبّتاً.
Speak and watch its bar move	تكلم وشاهد الشريط يتحرك
MICROPHONES	الميكروفونات
THIS PC'S SOUND — a video, Zoom, a stream	صوت هذا الكمبيوتر — فيديو، Zoom، بث
Best: a feed from the sound desk. To test with a recording: the console's microphone menu →	الأفضل: خط من مكسر الصوت. للتجربة بتسجيل: قائمة الميكروفون في البرنامج ←
Arabic only	عربي فقط
English only	إنجليزي فقط
Arabic + English catches English quotes without switching.	عربي + إنجليزي يلتقط الاقتباسات الإنجليزية بدون تبديل.
End of a sentence	نهاية الجملة
The pause that ends it	السكتة التي تنهيها
Shorter: verses appear sooner. Longer: fewer sentences cut by a breath.	أقصر: الآيات تظهر أسرع. أطول: جمل أقل تنقطع بنَفَس.
Voice sensitivity	حساسية الصوت
Higher if quiet speech is missed; lower if music is taken for speech.	أعلى إذا ضاع الكلام الهادئ؛ أقل إذا اعتُبرت الموسيقى كلاماً.
Microphone volume	صوت الميكروفون
Make a quiet microphone louder	علِّ صوت الميكروفون الضعيف
For listening and for the recording.	للاستماع وللتسجيل.
Run the speech model on	شغّل نموذج الكلام على
Graphics card	كارت الشاشة
Processor	المعالج
Automatic: the graphics card when it can, else the processor. Changing it restarts the engine.	تلقائي: كارت الشاشة إن أمكن، وإلا المعالج. التغيير يعيد تشغيل المحرك.
Records	السجلات
Kept on this PC	محفوظة على هذا الكمبيوتر
Each service's history (what was heard and shown) and the logs (60 days) are always kept.	سجل كل خدمة (ما سُمع وما عُرض) والسجلات (٦٠ يوماً) تُحفظ دائماً.
History folder	مجلد السجل
Log folder	مجلد السجلات
Recordings folder	مجلد التسجيلات
Record what is listened to	سجّل ما يُسمع
About 11 MB an hour, kept	حوالي 11 ميجا في الساعة، تُحفظ
weeks.	أسابيع.
Send statistics to help app development	أرسل إحصائيات لمساعدة تطوير البرنامج
English on screen	الإنجليزي على الشاشة
Under the Arabic	تحت العربي
Getting the list…	جارٍ جلب القائمة…
Free for churches: make an account at	مجاني للكنائس: اعمل حساباً على
→ paste the key here.	← الصق المفتاح هنا.
✓ ESV key saved on this PC	✓ مفتاح ESV محفوظ على هذا الكمبيوتر
Test	جرّب
Cancel	إلغاء
NIV, NKJV and others come from	ترجمات NIV وNKJV وغيرها تأتي من
: its free plan gives up to 3 of them.	: الخطة المجانية تعطي حتى ٣ منها.
Add them to your API.Bible app and paste its key here.	أضفها لتطبيقك في API.Bible والصق مفتاحه هنا.
✓ API.Bible key saved on this PC	✓ مفتاح API.Bible محفوظ على هذا الكمبيوتر
English quotes are found in any translation. Its initials show after each verse.	الاقتباسات الإنجليزية تُوجد في أي ترجمة. حروفها الأولى تظهر بعد كل آية.
English quotes	الاقتباسات الإنجليزية
Show the Arabic verse with the English under it	اعرض الآية العربية والإنجليزية تحتها
Detection	الاكتشاف
Auto-show	العرض التلقائي
References said go up by themselves	الشواهد التي تُقال تظهر وحدها
On	تشغيل
Show the next verse when it is read	اعرض الآية التالية عند قراءتها
In a reading, move on as each verse ends	في القراءة، انتقل عند نهاية كل آية
In an announced passage, or after 3 verses in a row. It stops at the end of a chapter.	في فقرة مُعلنة، أو بعد ٣ آيات متتالية. يتوقف عند نهاية الأصحاح.
How early: 0 waits for the last word; 1 s is about two words before it.	متى: 0 ينتظر آخر كلمة؛ 1 ث حوالي كلمتين قبلها.
Follow “next verse”	تابع «الآية التالية»
«العدد اللي بعده» · “next verse”	«العدد اللي بعده»
Move to the next or previous verse when it is said	انتقل للآية التالية أو السابقة عندما تُقال
A bare «اللي بعده» counts only during a reading.	«اللي بعده» وحدها تُحسب فقط أثناء القراءة.
A song's words from the song list	كلمات ترنيمة من قائمة الترانيم
Show the slide being sung	اعرض الشريحة التي تُرنَّم
While a song's words are on the screen. Off by default: the slides move with ← → or a click.	أثناء عرض كلمات ترنيمة. مطفأ في البداية: الشرائح تتحرك بـ ← → أو بضغطة.
When the next slide goes up. It keeps time with the music, even when the words are not heard.	متى تظهر الشريحة التالية. يتبع إيقاع الموسيقى، حتى عندما لا تُسمع الكلمات.
Catch quotes	التقاط الاقتباسات
Verses quoted without a reference	آيات مقتبسة بدون شاهد
Auto-show quotes	اعرض الاقتباسات تلقائياً
Put them on screen by themselves	ضعها على الشاشة وحدها
Only clear quotes, about 6 words of the verse in a row. Off by default: a few words can point to the wrong verse.	الاقتباسات الواضحة فقط، حوالي ٦ كلمات متتالية من الآية. مطفأ في البداية: كلمات قليلة قد تشير لآية خطأ.
Show a quote while it is still being said	اعرض الاقتباس وهو ما زال يُقال
Set prayers	الصلوات الثابتة
Said every service	تُقال كل خدمة
Not quotes: «باسم الآب والابن والروح القدس» should not bring up Matthew 28:19. Each is known by its first five words.	ليست اقتباسات: «باسم الآب والابن والروح القدس» لا يجب أن تُظهر متى ٢٨: ١٩. كل واحدة تُعرف بأول خمس كلمات.
＋ Add one	＋ أضف واحدة
Save	احفظ
Back to the built-in list	رجوع للقائمة الأصلية
Ignore	تجاهل
: not a quote.	: ليست اقتباساً.
: a card, never on screen by itself.	: بطاقة، لا تظهر على الشاشة وحدها أبداً.
Show passage	اعرض الفقرة
: goes up like a clear quote.	: تظهر مثل اقتباس واضح.
YouTube videos	فيديوهات يوتيوب
Playlists	القوائم
Saved on this PC	محفوظة على هذا الكمبيوتر
Add	أضف
When a title is said («هنرنم ترنيمة …»), its video is ready in the console.	عندما يُقال اسم («هنرنم ترنيمة …»)، يكون الفيديو جاهزاً في البرنامج.
Detect titles	اكتشف الأسماء
Play automatically	شغّل تلقائياً
Play a hymn on the display when it is announced	شغّل الترنيمة على العرض عند إعلانها
Only when singing is announced («خلونا نرنم …», “let's sing …”). Otherwise its card has a Play button.	فقط عند إعلان الترنيم («خلونا نرنم …»). وإلا يكون في بطاقتها زر تشغيل.
Play each hymn by itself only once	شغّل كل ترنيمة وحدها مرة واحدة فقط
Display	العرض
Arabic font	الخط العربي
Tashkeel	التشكيل
Show tashkeel	اعرض التشكيل
English underneath	الإنجليزي تحت
Text size	حجم الخط
Line spacing	المسافة بين السطور
Between verses	بين الآيات
Fade + rise	تلاشي + صعود
Fade	تلاشي
Slide up	انزلاق لأعلى
Slide sideways	انزلاق جانبي
Instant (no animation)	فوري (بدون حركة)
Speed	السرعة
▶ Try it in the preview	▶ جرّبه في المعاينة
Display screen	شاشة العرض
Show the display on	افتح العرض على
Automatic: the second screen (projector)	تلقائي: الشاشة الثانية (الداتا شو)
With one screen it opens as a window. Double-click it for full screen.	مع شاشة واحدة يُفتح كنافذة. اضغطه مرتين لملء الشاشة.
Open the display	افتح العرض
When the app starts	عند بدء البرنامج
Reference after the verse	الشاهد بعد الآية
Show it	اعرضه
About	عن البرنامج
. Free to share with other churches:	. مجاني للمشاركة مع الكنائس الأخرى:
Updates	التحديثات
Update by itself when a new version is out	حدّث نفسه عند صدور نسخة جديدة
Check now	افحص الآن
Restart now	أعد التشغيل الآن
Open the download page	افتح صفحة التنزيل
Preview	المعاينة
Saved. Every display changes as you go.	حُفظ. كل العروض تتغير مباشرة.
Phone remote	ريموت الموبايل
On a phone on the same Wi-Fi, open	على موبايل في نفس الواي فاي، افتح
and enter the PIN	وادخل الرقم السري
The first time, the phone warns about the address: choose	أول مرة، يحذّر الموبايل من العنوان: اختر
From any network	من أي شبكة
For a phone on mobile data or another Wi-Fi. The link changes each time; no PIN needed.	لموبايل على بيانات الموبايل أو واي فاي آخر. الرابط يتغير كل مرة؛ بدون رقم سري.
Scan it with the phone's camera.	امسحه بكاميرا الموبايل.
Copy link	انسخ الرابط
New link	رابط جديد
Ideas and problems	أفكار ومشاكل
Something not working, or an idea that would help?	شيء لا يعمل، أو فكرة تفيد؟
Write to the developer	راسل المطوّر
A problem	مشكلة
An idea	فكرة
The app's version and this PC's name go with it.	نسخة البرنامج واسم هذا الكمبيوتر يُرسلان معها.
The words, as they are said	الكلمات، كما تُقال
(comes with the app)	(مع البرنامج)
Sending…	جارٍ الإرسال…
Write what happened, or your idea.	اكتب ما حدث، أو فكرتك.
Write your email address, so the developer can answer.	اكتب بريدك الإلكتروني، ليرد المطوّر.
A verse or hymn: يوحنا ٣ ١٦	آية أو ترنيمة: يوحنا ٣ ١٦
Hold to speak	اضغط مطولاً للكلام
Hold to speak, then let go	اضغط مطولاً وتكلم، ثم اترك
The song's slides	شرائح الترنيمة
What was on the screen before	ما كان على الشاشة قبل
Clear the screen	امسح الشاشة
Show the newest verse found	اعرض أحدث آية وُجدت
The next item of the service plan	البند التالي في ترتيب الخدمة
Title (optional): Announcements	العنوان (اختياري): إعلانات
The words to show: an announcement, prayer points…	الكلام المعروض: إعلان، طلبات صلاة…
Find a book, or type يوحنا ٣ ١٦	ابحث عن سفر، أو اكتب يوحنا ٣ ١٦
Testament	العهد
Any song or video	أي ترنيمة أو فيديو
Clear the search	امسح البحث
Find a hymn in your playlists	ابحث عن ترنيمة في قوائمك
Remote sections	أقسام الريموت
Chapters	الأصحاحات
Close	إغلاق
Not connected	غير متصل
Listen	استماع
Connect to the church computer	اتصل بكمبيوتر الكنيسة
Enter the PIN shown in Arabic Church Assistant, under Settings → Phone remote.	ادخل الرقم السري الظاهر في البرنامج، في الإعدادات ← ريموت الموبايل.
PIN	الرقم السري
Connect	اتصل
The phone shows and moves what is on the projector: verses, song slides, videos and messages.	الموبايل يعرض ويحرّك ما على الداتا شو: آيات، شرائح ترانيم، فيديوهات ورسائل.
Works on the church Wi-Fi, or from any network with the link from the QR code.	يعمل على واي فاي الكنيسة، أو من أي شبكة برابط رمز QR.
A verse or a hymn to show	آية أو ترنيمة للعرض
On the screen	على الشاشة
Playing	يُشغَّل
Quieter	أهدأ
Louder	أعلى
Stop	إيقاف
Newest	الأحدث
Found while listening	وُجدت أثناء الاستماع
See all	الكل
Service plan	ترتيب الخدمة
Message on the screen	رسالة على الشاشة
Announcements, prayer points	إعلانات، طلبات صلاة
Show the message	اعرض الرسالة
Find a book or a verse	ابحث عن سفر أو آية
Old Testament	العهد القديم
New Testament	العهد الجديد
العهد القديم · Old Testament	العهد القديم
العهد الجديد · New Testament	العهد الجديد
Books	الأسفار
On the screen now	على الشاشة الآن
Search YouTube	ابحث في يوتيوب
Your playlists and the video database	قوائمك وقاعدة الفيديوهات
Find a hymn	ابحث عن ترنيمة
From the video database	من قاعدة الفيديوهات
How to say it	كيف تقولها
It follows the screen: a new slide or verse comes in by itself.	يتبع الشاشة: الشريحة أو الآية الجديدة تأتي وحدها.
Translate all	ترجم الكل
Previous	السابق
Screen	الشاشة
Translate	ترجمة
Show fewer	أقل
Choose the verse	اختر الآية
Add to the plan	أضف للترتيب
Added to the plan	أُضيفت للترتيب
Connected	متصل
The screen is clear	الشاشة فارغة
Listening. Tap to stop.	يستمع. اضغط للإيقاف.
Not listening. Tap to start.	لا يستمع. اضغط للبدء.
Hold is off. Tap to stop the screen changing by itself.	الانتظار مطفأ. اضغط لإيقاف تغيّر الشاشة وحدها.
Hold is on: nothing goes up by itself. Tap to turn it off.	الانتظار شغّال: لا شيء يظهر وحده. اضغط لإطفائه.
: its free plan gives up to 3 of them. Add them to your API.Bible app and paste its key here.	: الخطة المجانية تعطي حتى ٣ منها. أضفها لتطبيقك في API.Bible والصق مفتاحه هنا.
Ready	جاهز
Not installed	غير مُثبّت
Stopped	متوقف
Starting…	يبدأ…
Loading the model…	تحميل النموذج…
No speech model	لا يوجد نموذج كلام
Problem	مشكلة
🎤 Windows default microphone	🎤 ميكروفون Windows الأصلي
the model on this PC	النموذج على هذا الكمبيوتر
free	مجاني
offline	بدون إنترنت
Online	أونلاين
Check again	افحص مرة أخرى
at the last word	عند آخر كلمة
as its words begin	مع بداية كلماتها
Turn off	أطفئ
No playlists yet.	لا توجد قوائم بعد.
Classic Naskh, very readable (default)	نسخ كلاسيكي، واضح جداً (الأصلي)
Traditional book style	أسلوب الكتب التقليدي
Traditional, large letters	تقليدي، حروف كبيرة
Modern, clean	حديث، نظيف
Modern, light	حديث، خفيف
Modern, wide	حديث، عريض
Geometric Kufi	كوفي هندسي
This is the newest version.	هذه أحدث نسخة.
Paste the new key	الصق المفتاح الجديد
Remove	احذف
Close settings	أغلق الإعدادات
Looking for a new version…	جارٍ البحث عن نسخة جديدة…
Restarting…	جارٍ إعادة التشغيل…
Could not read the list.	تعذرت قراءة القائمة.
Testing…	جارٍ التجربة…
Asking API.Bible…	جارٍ سؤال API.Bible…
Refreshing…	جارٍ التحديث…
Only on the PC the app runs on.	فقط على الكمبيوتر الذي يعمل عليه البرنامج.
On. The link changes when the app restarts (scan again then).	شغّال. الرابط يتغير عند إعادة تشغيل البرنامج (امسحه مرة أخرى وقتها).
Opening a new address…	جارٍ فتح عنوان جديد…
Copied	نُسخ
Follow along on your phone	تابع على موبايلك
Share	مشاركة
On screen	على الشاشة
QR code for this page	رمز QR لهذه الصفحة
Scan it with the phone's camera.	امسحه بكاميرا الموبايل.
Scan it with the phone's camera. It works on any network.	امسحه بكاميرا الموبايل. يعمل على أي شبكة.
Scan it with the phone's camera. It works on the church Wi-Fi.	امسحه بكاميرا الموبايل. يعمل على واي فاي الكنيسة.
Link copied	نُسخ الرابط
Nothing found.	لم يُعثر على شيء.
Searching YouTube…	جارٍ البحث في يوتيوب…
Verse on the screen	آية على الشاشة
Song on the screen	ترنيمة على الشاشة
A video is playing	فيديو يُعرض
A picture is showing	صورة معروضة
Nothing to translate	لا شيء للترجمة
Being said	يُقال الآن
Enter the PIN first.	أدخل الرقم السري أولاً.
Link expired	انتهى الرابط
Wrong PIN	رقم سري خاطئ
Hymn named	ترنيمة بالاسم
Asked for on the phone	طُلبت من الموبايل
Heard sung	سُمعت تُرنَّم
From your playlists · it started by itself	من قوائمك · بدأت وحدها
From your playlists · heard	من قوائمك · سُمعت
Show this verse instead	اعرض هذه الآية بدلاً منها
The message is on the screen	الرسالة على الشاشة
Hold is on: nothing goes up by itself	الانتظار شغّال: لا شيء يظهر وحده
Hold is off	الانتظار مطفأ
Stopped listening	توقف الاستماع
Play now	شغّل الآن
In plan	في الترتيب
Removed from the plan	حُذفت من الترتيب
Already in your videos	موجود في فيديوهاتك
Added to your videos	أُضيف إلى فيديوهاتك
Not in your playlists.	ليست في قوائمك.
No videos yet.	لا توجد فيديوهات بعد.
When a song, a verse or a message is on the screen, its words come here with their English.	عندما تكون ترنيمة أو آية أو رسالة على الشاشة، تظهر كلماتها هنا مع الإنجليزية.
Not listening right now: what is said comes here while the church computer listens.	لا يستمع الآن: ما يُقال يظهر هنا عندما يستمع كمبيوتر الكنيسة.
Not listening: what is said comes here while Arabic Church Assistant listens (Listen, at the top).	لا يستمع: ما يُقال يظهر هنا عندما يستمع البرنامج (زر الاستماع في الأعلى).
Listening… what is said comes here.	يستمع… ما يُقال يظهر هنا.
Try again	حاول مرة أخرى
Press Enter to show it on the screen.	اضغط Enter لعرضها على الشاشة.
No book by that name.	لا يوجد سفر بهذا الاسم.
Microphone ready. Now hold the button while you speak.	الميكروفون جاهز. اضغط على الزر مع الاستمرار وأنت تتكلم.
Listening… let go to send	يستمع… اترك الزر للإرسال
Say a verse («يوحنا ٣ ١٦») or a hymn title	قل آية («يوحنا ٣ ١٦») أو اسم ترنيمة
Keep holding the microphone button while you speak.	استمر في الضغط على زر الميكروفون وأنت تتكلم.
Scan the QR code in Arabic Church Assistant, under Settings → Phone remote.	امسح رمز QR في البرنامج، من الإعدادات ← ريموت الموبايل.
Viewer	صفحة المتابعة
For anyone in church: what is on the screen and what is said, in English. No PIN, and it changes nothing.	لأي شخص في الكنيسة: ما على الشاشة وما يُقال، بالإنجليزية. بدون رقم سري، ولا تغيّر شيئاً.
QR code for the viewer	رمز QR لصفحة المتابعة
Works on any network while "From any network" is on.	تعمل على أي شبكة ما دام «من أي شبكة» مفعّلاً.
Works on the church Wi-Fi. Turn on "From any network" for a link that works anywhere.	تعمل على واي فاي الكنيسة. فعّل «من أي شبكة» لرابط يعمل في أي مكان.
no sound for a few seconds	لا صوت لبضع ثوانٍ
it stopped	توقف
Windows default microphone	ميكروفون Windows الأصلي
Sent to the console.	أُرسلت للبرنامج.
The verse	الآية
Type the message first	اكتب الرسالة أولاً
`;
  // strings with a number or a name in them
  const RX = [
    [/^(\d+) verses, one at a time \(→\)$/, '$1 آيات، واحدة كل مرة (←)'],
    [/^Show verse (\d+)$/, 'اعرض الآية $1'],
    [/^Not on screen: (.+)$/, 'ليست على الشاشة: $1'],
    [/^Shift\+click another verse to show (.+) to it\.$/, 'اضغط Shift مع آية أخرى لعرض من $1 إليها.'],
    [/^Message: (.*)$/, 'رسالة: $1'],
    [/^Speech: (.+)$/, (m, a) => 'الكلام: ' + t(a)],
    [/^testing: (.+)$/, 'تجربة: $1'],
    [/^PC sound: (.+)$/, 'صوت الكمبيوتر: $1'],
    [/^From another PC on this network: (.+)$/, 'من كمبيوتر آخر على نفس الشبكة: $1'],
    [/^([\d.]+) s before its words$/, '$1 ث قبل كلماتها'],
    [/^([\d.]+) s after its words$/, '$1 ث بعد كلماتها'],
    [/^Play its video: (.+)$/, 'شغّل الفيديو: $1'],
    [/^slide (\d+) of (\d+)$/, 'شريحة $1 من $2'],
    [/^On screen: (.+)$/, 'على الشاشة: $1'],
    [/^Playing: (.+)$/, 'يُشغَّل: $1'],
    [/^(\d+) on$/, '$1 شغّال'],
    [/^See all \((\d+)\)$/, 'الكل ($1)'],
    [/^This PC: (.+) → (.+)$/, (m, a, b) => 'هذا الكمبيوتر: ' + a + ' ← ' + t(b)],
    [/^Windows default microphone \((.+)\)$/, 'ميكروفون Windows الأصلي ($1)'],
    [/^Everything this PC plays \((.+)\)$/, 'كل ما يشغّله هذا الكمبيوتر ($1)'],
    [/^(\d+) translations: (\d+) on this PC, the ESV, (\d+) from API\.Bible \(list of (.+)\)\.$/, '$1 ترجمة: $2 على هذا الكمبيوتر، وESV، و$3 من API.Bible (قائمة $4).'],
    [/^([\d.]+) s before the end$/, '$1 ث قبل النهاية'],
    [/^Version (.+)$/, 'النسخة $1'],
    [/^Verse: (.+)$/, 'الآية: $1'],
    [/^It could not start: (.+)$/, 'لم يبدأ: $1'],
    [/^Listening to: (.+), in (.+)\. Click to change\.$/, (m, a, b) => `يستمع إلى: ${t(a)}، ${t(b)}. اضغط للتغيير.`],
    [/^The input stopped \((.+)\)\. Reconnecting…$/, (m, a) => `توقف الصوت الداخل (${t(a)}). جارٍ إعادة الاتصال…`],
    [/^Not translated: (.+)$/, (m, a) => 'لم تُترجم: ' + t(a)],
    [/^Translation paused: (.+)$/, (m, a) => 'الترجمة متوقفة مؤقتاً: ' + t(a)],
    [/^Google Translate asked us to wait \(too many requests\)\.\s*(.*)$/, (m, a) => 'طلبت خدمة Google Translate أن ننتظر (طلبات كثيرة).' + (a ? ' ' + t(a) : '')],
    [/^It tries again by itself at (.+)\.$/, 'تحاول مرة أخرى وحدها الساعة $1.'],
    [/^Lost touch with Arabic Church Assistant: (.+)$/, 'انقطع الاتصال بالبرنامج: $1'],
    [/^Microphone not allowed: (.+)$/, 'الميكروفون غير مسموح: $1'],
    [/^Could not send: (.+)$/, 'تعذّر الإرسال: $1'],
    [/^The microphone needs the secure address: (.+)$/, 'الميكروفون يحتاج العنوان الآمن: $1'],
  ];
  const AR = new Map();
  for (const line of PAIRS.split('\n')) {
    const i = line.indexOf('\t');
    if (i > 0) AR.set(line.slice(0, i).trim(), line.slice(i + 1).trim());
  }

  function core(k) {
    if (AR.has(k)) return AR.get(k);
    for (const [r, f] of RX) if (r.test(k)) return k.replace(r, f);
    return null;
  }
  // the Arabic for one English string (the same string when there is none); the spaces around it are kept
  function t(s) {
    if (lang !== 'ar' || !s || !/[A-Za-z]/.test(s)) return s;
    const k = s.replace(/\s+/g, ' ').trim();
    let v = core(k);
    if (v == null && k.includes(' · ')) {                   // "Speech: Arabic + English · Soniox · listening"
      const parts = k.split(' · ').map(p => { const x = core(p); return x == null ? p : x; });
      if (parts.some((p, i) => p !== k.split(' · ')[i])) v = parts.join(' · ');
    }
    if (v == null) return s;
    return s.match(/^\s*/)[0] + v + s.match(/\s*$/)[0];
  }

  const ATTRS = ['title', 'placeholder', 'aria-label'];
  const SKIP = 'script,style,[data-no-i18n],.no-i18n';
  const KEEP = 'textarea,code,kbd,pre,[contenteditable="true"]';          // their words stay; their tooltips change
  function text(n) { const p = n.parentElement; if (p && p.closest(KEEP)) return; const v = t(n.nodeValue); if (v !== n.nodeValue) n.nodeValue = v; }
  function attrs(el) {
    for (const a of ATTRS) { const x = el.getAttribute(a); if (x) { const v = t(x); if (v !== x) el.setAttribute(a, v); } }
  }
  function walk(n) {
    if (n.nodeType === 3) return text(n);
    if (n.nodeType !== 1 || n.matches(SKIP)) return;
    attrs(n);
    for (let c = n.firstChild; c; c = c.nextSibling) walk(c);
  }
  const skipped = n => { const el = n.nodeType === 1 ? n : n.parentElement; return !el || !!el.closest(SKIP); };
  let observer = null;
  function start() {
    if (!document.getElementById('i18nStyle')) {
      const st = document.createElement('style');
      st.id = 'i18nStyle';
      // the Arabic UI font, and each line of text running right to left (the layout itself stays as it is)
      st.textContent = 'html[data-ui="ar"]{--ui:"IBM Plex Sans Arabic","Segoe UI",Tahoma,sans-serif}' +
        'html[data-ui="ar"] body{font-family:"IBM Plex Sans Arabic","Segoe UI",Tahoma,sans-serif}' +
        'html[data-ui="ar"] body :not(svg,svg *,[data-no-i18n],[data-no-i18n] *){unicode-bidi:plaintext}';
      (document.head || root).appendChild(st);
    }
    walk(root);
    if (observer) return;
    observer = new MutationObserver(list => {
      for (const m of list) {
        if (m.type === 'childList') { for (const n of m.addedNodes) if (!skipped(n)) walk(n); }
        else if (m.type === 'characterData') { if (!skipped(m.target)) text(m.target); }
        else if (!skipped(m.target)) attrs(m.target);
      }
    });
    observer.observe(root, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ATTRS });
  }

  window.I18N = {
    get lang() { return lang; },
    t,
    // Arabic from now on (the welcome, when it is chosen there); English again needs the page to open again
    use(l) { if (l !== 'ar' || lang === 'ar') return; lang = 'ar'; root.dataset.ui = 'ar'; root.lang = 'ar'; start(); },
  };
  if (lang === 'ar') {
    root.lang = 'ar';
    root.dataset.ui = 'ar';            // (the viewer on an Arabic phone came as "auto": its Arabic font and line direction too)
    if (document.readyState === 'loading') { start(); document.addEventListener('DOMContentLoaded', () => walk(root)); }
    else start();
  }
})();
