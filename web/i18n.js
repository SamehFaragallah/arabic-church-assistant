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
Start or stop listening (L)	ابدأ الاستماع أو أوقفه (L)
Sound level: it moves when someone speaks	مستوى الصوت: يتحرك عندما يتكلم أحد
What it listens to	ما يستمع إليه
Language	اللغة
What goes on screen without a click	ما يظهر على الشاشة دون نقر
How early the next slide goes up	مدى تقديم الشريحة التالية
Hold (H): nothing goes on screen by itself	انتظار (H): لا يُعرض شيء على الشاشة تلقائيًا
Search songs, the Bible and YouTube	ابحث في الترانيم والكتاب المقدس ويوتيوب
Ctrl+K or / from anywhere	Ctrl+K أو / من أي مكان
Search results	نتائج البحث
Open the display on the projector	افتح شاشة العرض على جهاز العرض
Settings	الإعدادات
Where in the recording	الموضع في التسجيل
Drag to jump in the recording	اسحب للانتقال إلى موضع آخر في التسجيل
Views	الأقسام
Transcript	ما يُقال
The speech engine	محرك الكلام
اكتب جملة للتجربة · type a sentence to test	اكتب جملة للتجربة
Type a sentence to test	اكتب جملة للتجربة
Detected	ما عُثر عليه
Find a verse: يوحنا ٣ ١٦ · John 3:16 · or its words	ابحث عن آية: يوحنا ٣ ١٦ · أو كلماتها
Find a verse	ابحث عن آية
Bible	الكتاب المقدس
Find a book… سفر · John	ابحث عن سفر…
Find a book	ابحث عن سفر
Find a song	ابحث عن ترنيمة
Add a newer copy of the song database	أضف نسخة أحدث من قاعدة بيانات الترانيم
A song's name or words: اشتياق	اسم الترنيمة أو كلماتها: اشتياق
Search the songs	ابحث في الترانيم
The song	الترنيمة
Find it on YouTube by its name and «كلمه ولحن»	ابحث عنها في يوتيوب باسمها مع «كلمه ولحن»
Videos	الفيديوهات
Where to look	أين تبحث
Notice when a title from our playlists is said	انتبه عند ذكر اسم من قوائمنا
Paste a YouTube playlist, video or channel link	الصق رابط قائمة تشغيل أو فيديو أو قناة على يوتيوب
A YouTube link	رابط يوتيوب
Its titles are listened for, and a hymn plays when it is announced	يستمع البرنامج إلى أسمائها، وتُشغَّل الترنيمة عند الإعلان عنها
Searched when a hymn is not in our playlists. Never plays by itself.	يُبحث فيها عندما لا تكون الترنيمة في قوائمنا، ولا تُشغَّل تلقائيًا أبدًا.
Search YouTube: a hymn's name, ترنيمة…	ابحث في يوتيوب: اسم ترنيمة…
Search	بحث
Images	الصور
What to show	ما يُعرض
How much of the picture	مقدار ما يُعرض من الصورة
Drag to choose the part that goes on screen	اسحب لاختيار الجزء الذي يظهر على الشاشة
Zoom out	تصغير
Zoom	تكبير
Zoom in	تكبير
Save the part in the frame as a new picture	احفظ الجزء الموجود في الإطار كصورة جديدة
Plan	الترتيب
One per line: يوحنا ٣: ١٦ · رومية ٨: ٢٨-٣٠ · John 14:6 · or a hymn title	واحد في كل سطر: يوحنا ٣: ١٦ · رومية ٨: ٢٨-٣٠ · أو اسم ترنيمة
History	السجل
Which service	أي خدمة
Save this service's verses and transcript as a text file	احفظ آيات هذه الخدمة وما قيل فيها في ملف نصي
Open the folder with all the services	افتح المجلد الذي يحتوي على كل الخدمات
On screen	على الشاشة
Display preview	معاينة شاشة العرض
Video position	موضع الفيديو
Drag to go to another part of the video	اسحب للانتقال إلى جزء آخر من الفيديو
Back 10 seconds	رجوع ١٠ ثوانٍ
Forward 10 seconds	تقديم ١٠ ثوانٍ
Mute / unmute the video	كتم صوت الفيديو / إعادته
Volume	مستوى الصوت
Video volume	مستوى صوت الفيديو
The slide before (←)	الشريحة السابقة (←)
The next slide (→)	الشريحة التالية (→)
All the slides of this song	كل شرائح هذه الترنيمة
Zoom out (−)	تصغير (−)
Zoom in (+)	تكبير (+)
The whole picture (0)	الصورة كاملة (0)
Previous verse (←)	الآية السابقة (←)
Next verse (→)	الآية التالية (→)
Back to what was on screen before (Backspace)	ارجع إلى ما كان على الشاشة من قبل (Backspace)
Clear the screen (Esc)	امسح الشاشة (Esc)
Title (optional): إعلانات · Announcements	العنوان (اختياري): إعلانات
Title	العنوان
The message: a sermon title, prayer points, an announcement…	الرسالة: عنوان عظة، طلبات صلاة، إعلان…
Message	الرسالة
Layout	التنسيق
Background	الخلفية
The link	الرابط
Click to select, then copy	انقر لتحديده، ثم انسخه
Dismiss	إغلاق
Its words on the screen, a slide at a time	كلماتها على الشاشة، شريحةً تلو الأخرى
Look for it on YouTube, with «كلمه ولحن» (Videos)	ابحث عنها في يوتيوب مع «كلمه ولحن» (الفيديوهات)
Never put this verse up by itself when it is quoted	لا تعرض هذه الآية تلقائيًا عند اقتباسها
Add to the service plan	أضفها إلى ترتيب الخدمة
Start listening	ابدأ الاستماع
Stop listening	أوقف الاستماع
AR+EN	ع+EN
Listen to	الاستماع إلى
Microphone	الميكروفون
Arabic + English	العربية + الإنجليزية
The pastor's microphone, this PC's own sound, or a recording to test with	ميكروفون المتحدث، أو صوت هذا الكمبيوتر، أو تسجيل للتجربة
Arabic	العربية
English	الإنجليزية
Speech recognition:	التعرف على الكلام:
change in Settings	يمكن تغييره من الإعدادات
Automatic	تلقائي
References	الشواهد
A verse named aloud, «يوحنا ٣: ١٦», goes up	عندما يُذكر شاهد مثل «يوحنا ٣: ١٦»، تظهر الآية
Clear quotes	الاقتباسات الواضحة
A clear quote of a verse goes up	عندما تُقتبس آية بوضوح، تظهر
Look for quotes	البحث عن الاقتباسات
Quoted verses are found and listed	يعثر على الآيات المقتبسة ويضعها في القائمة
Follow the reading	متابعة القراءة
The next verse goes up as it is read	تظهر الآية التالية أثناء قراءتها
Follow the song	متابعة الترنيمة
The slide being sung goes up	تظهر الشريحة التي تُرنَّم الآن
Next slide	الشريحة التالية
Announced hymns	الترانيم المُعلن عنها
A hymn from our playlists plays when it is announced	تُشغَّل الترنيمة من قوائمنا عند الإعلان عنها
Hold stops all of these until it is turned off.	يوقف الانتظار كل ذلك حتى يُلغى.
Hold	انتظار
move	تنقّل
show or play	اعرض أو شغّل
close	إغلاق
A reference like «يوحنا ٣ ١٦» or «John 3:16» goes straight to the verse	شاهد مثل «يوحنا ٣ ١٦» أو «John 3:16» ينقلك إلى الآية مباشرة
Projector	جهاز العرض
Pause	إيقاف مؤقت
Stop test	أوقف التجربة
Live	مباشر
Lyrics	الكلمات
Made by	من إعداد
Loading…	جارٍ التحميل…
Clear	مسح
Press	اضغط
. What is said shows here.	. سيظهر هنا ما يُقال.
To test: the microphone menu →	للتجربة: قائمة الميكروفون ←
Test with a recording or video…	جرّب بتسجيل أو فيديو…
, or type a sentence below.	، أو اكتب جملة بالأسفل.
Send	إرسال
Verses and hymns show up here as they are said.	تظهر الآيات والترانيم هنا فور ذكرها. الزر
puts one on screen.	يعرضها على الشاشة.
Show	اعرض
or	أو
Play	شغّل
Went on screen by itself	ظهرت على الشاشة تلقائيًا
Not on screen	ليست على الشاشة
Song database…	قاعدة بيانات الترانيم…
Add the song database:	أضف قاعدة بيانات الترانيم:
, or a newer	، أو ملفًا أحدث:
file.	.
Choose the song database…	اختر قاعدة بيانات الترانيم…
No song chosen	لم تُختر ترنيمة بعد
YouTube: كلمه ولحن	يوتيوب: كلمه ولحن
Show from the start	اعرض من البداية
Choose a song on the left, then click a slide to show it.	اختر ترنيمة من اليسار، ثم انقر على شريحة لعرضها.
move between slides.	للتنقل بين الشرائح.
YouTube	يوتيوب
Our playlists	قوائمنا
Video database	قاعدة بيانات الفيديوهات
Listen for our playlists' titles	الانتباه لأسماء قوائمنا
Playlists and channels	القوائم والقنوات
Add to our playlists	أضفها إلى قوائمنا
Add to the video database	أضفها إلى قاعدة بيانات الفيديوهات
Just mentioned	ذُكرت للتو
Upload	رفع
Drop pictures here, paste one (	اسحب الصور وأفلتها هنا، أو الصق صورة (
), or	)، أو
choose files	اختر ملفات
PNG, JPG, GIF or WebP. Kept on this PC.	صور PNG أو JPG أو GIF أو WebP، تُحفظ على هذا الكمبيوتر.
No picture chosen	لم تُختر صورة بعد
Whole picture	الصورة كاملة
Part of it	جزء منها
Press a picture to show it. Zoom and drag to show a part;	اضغط على صورة لعرضها. كبّر واسحب لعرض جزء منها؛
Crop	قص
saves that part.	يحفظ هذا الجزء.
Show on screen	اعرض على الشاشة
List the service's verses and hymns. Click one to show it;	اكتب آيات الخدمة وترانيمها. انقر على أي منها لعرضه؛
Next in plan	التالي في الترتيب
) goes down the list.	) ينتقل إلى التالي في القائمة.
Add to plan	أضف إلى الترتيب
Clear the plan	امسح الترتيب
Save as text…	احفظ كنص…
Open folder	افتح المجلد
Nothing showing	لا يُعرض شيء
Restart	من البداية
Mute	كتم الصوت
Unmute	إعادة الصوت
Stop video	أوقف الفيديو
Previous slide	الشريحة السابقة
See all the slides	اعرض كل الشرائح
Zoom −	تصغير −
Zoom +	تكبير +
Whole	كاملة
The arrow keys move the zoomed part while the picture is up.	تحرّك مفاتيح الأسهم الجزء المكبَّر أثناء عرض الصورة.
Prev	السابق
Next	التالي
Back	رجوع
Put a message on screen	اعرض رسالة على الشاشة
Display links: OBS, another PC	روابط شاشة العرض: OBS، أو كمبيوتر آخر
The look comes from	يأتي الشكل من
. A link made here changes it for one screen only, like a lower third in OBS.	. الرابط الذي تنشئه هنا يغيّره لشاشة واحدة فقط، مثل الثلث السفلي في OBS.
Layout: from Settings	التنسيق: من الإعدادات
Full screen	ملء الشاشة
Lower third	الثلث السفلي
Background: from Settings	الخلفية: من الإعدادات
Dark	داكن
Black	أسود
Light	فاتح
Transparent	شفاف
Green screen	شاشة خضراء
show newest	اعرض الأحدث
verse	آية
back	رجوع
clear	مسح
hold	انتظار
listen	استماع
next in plan	التالي في الترتيب
search	بحث
Song heard	سُمعت ترنيمة
Looking for its video…	جارٍ البحث عن الفيديو الخاص بها…
Other videos	فيديوهات أخرى
Open in Lyrics	افتح في الكلمات
Hymn announced	أُعلن عن ترنيمة
Search YouTube for it	ابحث عنها في يوتيوب
Hymn	ترنيمة
Song	ترنيمة
Picture	صورة
Open on YouTube	افتح في يوتيوب
Card only	بطاقة فقط
Mentioned	ذُكرت
Same chapter	الأصحاح نفسه
Quoted	اقتباس
Next verse	الآية التالية
Previous verse	الآية السابقة
Read on	متابعة القراءة
Set prayer	صلاة محفوظة
not sure	غير مؤكد
in the plan	في الترتيب
Not sure of the place	الموضع غير مؤكد
Click a verse to show it. Shift+click a second verse for a passage.	انقر على آية لعرضها. انقر على آية ثانية مع Shift لعرض مقطع.
Getting the songs ready: a few seconds…	جارٍ تجهيز الترانيم: ثوانٍ قليلة…
Show it again	اعرضها مرة أخرى
Show it again, whole	اعرضها كاملة مرة أخرى
Open it in Lyrics	افتحها في الكلمات
Show the words	اعرض الكلمات
Play it on screen	شغّلها على الشاشة
Play this video on screen	شغّل هذا الفيديو على الشاشة
On screen, zoomed in	على الشاشة، مكبَّرة
Just cropped	قُصّت للتو
All of it shows	تظهر كاملة
This part shows	يظهر هذا الجزء
the chorus	القرار
Take this list out of the video database	احذف هذه القائمة من قاعدة بيانات الفيديوهات
The video database has it	موجودة في قاعدة بيانات الفيديوهات
Remove this playlist	احذف هذه القائمة
+ Our playlists	+ قوائمنا
by itself: its title was said	تلقائيًا: ذُكر اسمها
by itself: reference heard	تلقائيًا: سُمع الشاهد
by itself: verse number heard	تلقائيًا: سُمع رقم الآية
by itself: quote heard	تلقائيًا: سُمع الاقتباس
by itself: quote heard (with the verses before it)	تلقائيًا: سُمع الاقتباس (مع الآيات السابقة له)
by itself: set prayer	تلقائيًا: صلاة محفوظة
by itself: “next verse” said	تلقائيًا: قيل «الآية التالية»
by itself: “previous verse” said	تلقائيًا: قيل «الآية السابقة»
by itself: followed the reading	تلقائيًا: مع متابعة القراءة
by itself: followed the reading (verse ended)	تلقائيًا: مع متابعة القراءة (انتهت الآية)
by itself: the reading stopped, back one verse	تلقائيًا: توقفت القراءة، فرجع آية
by itself: chapter announced, opening words heard	تلقائيًا: أُعلن الأصحاح وسُمعت كلماته الأولى
operator: a card	من الكمبيوتر: بطاقة
operator: Bible tab	من الكمبيوتر: الكتاب المقدس
operator: search	من الكمبيوتر: البحث
operator: plan	من الكمبيوتر: الترتيب
phone remote	ريموت الموبايل
operator: next / previous	من الكمبيوتر: التالي / السابق
operator: Enter	من الكمبيوتر: Enter
operator: transcript	من الكمبيوتر: ما يُقال
operator: history	من الكمبيوتر: السجل
operator	من الكمبيوتر
the video ended	انتهى الفيديو
— screen cleared	— مُسحت الشاشة
graphics card	كارت الشاشة
processor	المعالج
online	متصل بالإنترنت
listening	يستمع
not installed	غير مثبّت
stopped	متوقف
starting…	جارٍ البدء…
connecting…	جارٍ الاتصال…
loading the model…	جارٍ تحميل النموذج…
ready	جاهز
problem	مشكلة
no speech model	لا يوجد نموذج للتعرّف على الكلام
recording	يسجّل
Van Dyke (with tashkeel)	فاندايك (بالتشكيل)
Van Dyke	فاندايك
preparing quote search…	جارٍ تجهيز البحث في الاقتباسات…
preparing English quotes…	جارٍ تجهيز الاقتباسات الإنجليزية…
an online service	خدمة عبر الإنترنت
Bible not loaded	لم يُحمَّل الكتاب المقدس
Loading the Bible…	جارٍ تحميل الكتاب المقدس…
Hold is on.	الانتظار مفعّل.
Verses are still found and listed, but nothing goes on screen by itself.	ما زال يعثر على الآيات ويضعها في القائمة، لكن لا يُعرض شيء على الشاشة تلقائيًا.
Turn Hold off	ألغِ الانتظار
Display opened. Double-click it (or press F11) for full screen.	فُتحت شاشة العرض. انقر عليها نقرًا مزدوجًا (أو اضغط F11) لملء الشاشة.
Nothing to go back to.	لا يوجد ما يمكن الرجوع إليه.
Finished the recording.	انتهى التسجيل.
The display window was blocked. Click	مُنعت نافذة شاشة العرض. انقر
Open display	افتح شاشة العرض
again.	مرة أخرى.
Search settings	ابحث في الإعدادات
API key	مفتاح API
Search: NIV, King James, New Living…	ابحث: NIV، King James، New Living…
Search the translations	ابحث في الترجمات
English translations	الترجمات الإنجليزية
ESV API key	مفتاح ESV
API.Bible key	مفتاح API.Bible
Paste a YouTube playlist (or single video) link	الصق رابط قائمة تشغيل على يوتيوب (أو فيديو واحد)
QR code for the phone remote	رمز QR لريموت الموبايل
A new address: the old link stops working	عنوان جديد: سيتوقف الرابط القديم عن العمل
What happened, or what would help?	ماذا حدث، أو ما الذي قد يساعد؟
Your email, for an answer	بريدك الإلكتروني، لنرد عليك
Changes save by themselves	تُحفظ التغييرات تلقائيًا
← Back to the console	ارجع إلى البرنامج
Fold all	إغلاق الكل
Menus and help	القوائم والشرح
Listening	الاستماع
Speech engine	محرك الكلام
Restart it	أعد تشغيله
Show its log	اعرض السجل
Speech recognition	التعرف على الكلام
Free · online · needs Google Chrome	مجاني · عبر الإنترنت · يحتاج إلى Google Chrome
On this PC	على هذا الكمبيوتر
On this Mac	على جهاز Mac هذا
the model on this Mac	النموذج على جهاز Mac هذا
the model on this computer	النموذج على هذا الكمبيوتر
Apple chip	شريحة Apple
an Intel processor without AVX2 instructions	معالج Intel لا يدعم AVX2
Sameh's AI Speech Model on this computer where it runs (it downloads by itself), otherwise Google	نموذج سامح للكلام بالذكاء الاصطناعي على هذا الكمبيوتر إن كان يعمل عليه (يُنزَّل تلقائيًا)، وإلا Google
Paid, about $0.12 an hour · online · Arabic and English, also mixed	مدفوع، نحو ١٢ سنتًا في الساعة · عبر الإنترنت · العربية والإنجليزية، ومعًا أيضًا
and paste it here.	والصقه هنا.
Download it now	نزّله الآن
Stop the download	أوقف التنزيل
✓ Key saved on this PC	✓ المفتاح محفوظ على هذا الكمبيوتر
Change key	غيّر المفتاح
Save key	احفظ المفتاح
Tell it the Bible book names and hymn titles	عرّفه بأسماء أسفار الكتاب المقدس وأسماء الترانيم
About a third of a cent each time listening starts.	نحو ثلث سنت في كل مرة يبدأ فيها الاستماع.
Google and Soniox need internet. If they stop answering, the model on this PC takes over when it is installed.	يحتاج Google وSoniox إلى الإنترنت. وإذا توقفا عن الاستجابة، يتولى نموذج هذا الكمبيوتر الاستماع إن كان مثبّتًا.
Speak and watch its bar move	تكلّم وراقب حركة الشريط
MICROPHONES	الميكروفونات
THIS PC'S SOUND — a video, Zoom, a stream	صوت هذا الكمبيوتر — فيديو، أو Zoom، أو بث
Best: a feed from the sound desk. To test with a recording: the console's microphone menu →	الأفضل: خط مباشر من مكسر الصوت. للتجربة بتسجيل: قائمة الميكروفون في البرنامج ←
Arabic only	العربية فقط
English only	الإنجليزية فقط
Arabic + English catches English quotes without switching.	«العربية + الإنجليزية» يلتقط الاقتباسات الإنجليزية دون الحاجة إلى التبديل.
End of a sentence	نهاية الجملة
The pause that ends it	السكتة التي تُنهيها
Shorter: verses appear sooner. Longer: fewer sentences cut by a breath.	أقصر: تظهر الآيات أسرع. أطول: عدد أقل من الجمل ينقطع بسبب التنفس.
Voice sensitivity	حساسية الصوت
Higher if quiet speech is missed; lower if music is taken for speech.	ارفعها إن ضاع الكلام الهادئ، واخفضها إن حُسبت الموسيقى كلامًا.
Microphone volume	مستوى صوت الميكروفون
Make a quiet microphone louder	ارفع صوت الميكروفون الضعيف
For listening and for the recording.	للاستماع وللتسجيل.
Sameh's AI Speech Model	نموذج سامح للكلام بالذكاء الاصطناعي
Records	السجلات
Kept on this PC	محفوظة على هذا الكمبيوتر
Each service's history (what was heard and shown) and the logs (60 days) are always kept.	يُحفظ دائمًا سجل كل خدمة (ما سُمع وما عُرض) وملفات السجل (٦٠ يومًا).
History folder	مجلد السجل
Log folder	مجلد ملفات السجل
Recordings folder	مجلد التسجيلات
Record what is listened to	سجّل ما يُستمع إليه
About 11 MB an hour, kept	نحو 11 ميجابايت في الساعة، ويُحفظ
weeks.	أسابيع.
Send statistics to help app development	أرسل إحصاءات للمساعدة في تطوير البرنامج
English on screen	الإنجليزية على الشاشة
Under the Arabic	تحت العربية
Getting the list…	جارٍ جلب القائمة…
Free for churches: make an account at	مجاني للكنائس: أنشئ حسابًا على
→ paste the key here.	← الصق المفتاح هنا.
✓ ESV key saved on this PC	✓ مفتاح ESV محفوظ على هذا الكمبيوتر
Test	تجربة
Cancel	إلغاء
NIV, NKJV and others come from	تأتي ترجمات NIV وNKJV وغيرها من
: its free plan gives up to 3 of them.	: باقته المجانية تتيح حتى ٣ منها.
Add them to your API.Bible app and paste its key here.	أضفها إلى تطبيقك في API.Bible والصق مفتاحه هنا.
✓ API.Bible key saved on this PC	✓ مفتاح API.Bible محفوظ على هذا الكمبيوتر
English quotes are found in any translation. Its initials show after each verse.	يُعثر على الاقتباسات الإنجليزية في أي ترجمة، ويظهر اختصارها بعد كل آية.
English quotes	الاقتباسات الإنجليزية
Show the Arabic verse with the English under it	اعرض الآية بالعربية وتحتها الإنجليزية
Detection	الاكتشاف
Auto-show	العرض التلقائي
References said go up by themselves	تظهر الشواهد المذكورة تلقائيًا
On	مفعّل
Show the next verse when it is read	اعرض الآية التالية عند قراءتها
In a reading, move on as each verse ends	أثناء القراءة، انتقل مع نهاية كل آية
In an announced passage, or after 3 verses in a row. It stops at the end of a chapter.	في مقطع مُعلن، أو بعد ٣ آيات متتالية. ويتوقف عند نهاية الأصحاح.
How early: 0 waits for the last word; 1 s is about two words before it.	مدى التقديم: 0 ينتظر الكلمة الأخيرة؛ و1 ث نحو كلمتين قبلها.
Follow “next verse”	تابع «الآية التالية»
«العدد اللي بعده» · “next verse”	«العدد اللي بعده»
Move to the next or previous verse when it is said	انتقل إلى الآية التالية أو السابقة عند قولها
A bare «اللي بعده» counts only during a reading.	كلمة «اللي بعده» وحدها لا تُحتسب إلا أثناء القراءة.
A song's words from the song list	كلمات ترنيمة من قائمة الترانيم
Show the slide being sung	اعرض الشريحة التي تُرنَّم
While a song's words are on the screen. Off by default: the slides move with ← → or a click.	أثناء عرض كلمات الترنيمة على الشاشة. مُعطَّل في البداية: تتحرك الشرائح بـ ← → أو بنقرة.
When the next slide goes up. It keeps time with the music, even when the words are not heard.	متى تظهر الشريحة التالية. يواكب إيقاع الموسيقى، حتى إن لم تُسمع الكلمات.
Catch quotes	التقط الاقتباسات
Verses quoted without a reference	آيات تُقتبس دون شاهد
Auto-show quotes	اعرض الاقتباسات تلقائيًا
Put them on screen by themselves	اعرضها على الشاشة تلقائيًا
Only clear quotes, about 6 words of the verse in a row. Off by default: a few words can point to the wrong verse.	الاقتباسات الواضحة فقط، نحو ٦ كلمات متتالية من الآية. مُعطَّل في البداية: قد تشير كلمات قليلة إلى آية خاطئة.
Show a quote while it is still being said	اعرض الاقتباس أثناء قوله
Set prayers	الصلوات المحفوظة
Said every service	تُقال في كل خدمة
Not quotes: «باسم الآب والابن والروح القدس» should not bring up Matthew 28:19. Each is known by its first five words.	ليست اقتباسات: لا ينبغي أن تُظهر «باسم الآب والابن والروح القدس» متى ٢٨: ١٩. تُعرف كل منها من كلماتها الخمس الأولى.
＋ Add one	＋ أضف واحدة
Save	احفظ
Back to the built-in list	ارجع إلى القائمة الأصلية
Ignore	تجاهل
: not a quote.	: ليست اقتباسًا.
: a card, never on screen by itself.	: بطاقة، ولا تظهر على الشاشة تلقائيًا أبدًا.
Show passage	اعرض المقطع
: goes up like a clear quote.	: تظهر كالاقتباس الواضح.
YouTube videos	فيديوهات يوتيوب
Playlists	قوائم التشغيل
Saved on this PC	محفوظة على هذا الكمبيوتر
Add	إضافة
When a title is said («هنرنم ترنيمة …»), its video is ready in the console.	عند ذكر اسم («هنرنم ترنيمة …»)، يصبح الفيديو الخاص بها جاهزًا في البرنامج.
Detect titles	التقط الأسماء
Play automatically	التشغيل التلقائي
Play a hymn on the display when it is announced	شغّل الترنيمة على شاشة العرض عند الإعلان عنها
Only when singing is announced («خلونا نرنم …», “let's sing …”). Otherwise its card has a Play button.	فقط عندما يُعلن عن الترنيم («خلونا نرنم …»). وإلا ففي بطاقتها زر تشغيل.
Play each hymn by itself only once	شغّل كل ترنيمة تلقائيًا مرة واحدة فقط
Display	شاشة العرض
Arabic font	الخط العربي
Tashkeel	التشكيل
Show tashkeel	اعرض التشكيل
English underneath	الإنجليزية بالأسفل
Text size	حجم الخط
Line spacing	المسافة بين السطور
Between verses	بين الآيات
Fade + rise	تلاشٍ وصعود
Fade	تلاشٍ
Slide up	انزلاق لأعلى
Slide sideways	انزلاق جانبي
Instant (no animation)	فوري (دون حركة)
Speed	السرعة
▶ Try it in the preview	▶ جرّبه في المعاينة
Display screen	شاشة العرض
Show the display on	افتح شاشة العرض على
Automatic: the second screen (projector)	تلقائي: الشاشة الثانية (جهاز العرض)
With one screen it opens as a window. Double-click it for full screen.	مع شاشة واحدة يُفتح في نافذة. انقر عليه نقرًا مزدوجًا لملء الشاشة.
Open the display	افتح شاشة العرض
Close the display	أغلق شاشة العرض
Add pictures from your phone	أضف صورًا من الموبايل
Click to make the code larger	انقر لتكبير الرمز
Scan this with the phone's camera: the phone remote opens at Pictures, to add them right away. Works on any network.	امسح هذا الرمز بكاميرا الموبايل: يُفتح الريموت على الصور لتضيفها في الحال. يعمل من أي شبكة.
Scan this with the phone's camera on the church Wi-Fi: the phone remote opens at Pictures. The first time, it asks for the PIN (Settings → Phone remote).	امسح هذا الرمز بكاميرا الموبايل وهو على شبكة الواي فاي في الكنيسة: يُفتح الريموت على الصور. في المرة الأولى يطلب الرقم السري (الإعدادات ← ريموت الموبايل).
This PC is not on a network, so a phone cannot reach it. Connect it to the church Wi-Fi.	هذا الكمبيوتر غير متصل بشبكة، فلا يستطيع الموبايل الوصول إليه. صِله بشبكة الواي فاي في الكنيسة.
Its QR code: works on any network	رمز QR للصفحة: تعمل من أي شبكة
Its QR code: works on the church Wi-Fi	رمز QR للصفحة: تعمل على شبكة الواي فاي في الكنيسة
Display options	خيارات العرض
Display options (the display is open)	خيارات العرض (شاشة العرض مفتوحة)
Display options (the display is closed)	خيارات العرض (شاشة العرض مغلقة)
The screens	الشاشات
Duplicate	تكرار (Duplicate)
Extend: the projector is a screen of its own, and the display goes on it. Duplicate: the projector shows the same as this screen.	التوسيع: يصبح جهاز العرض شاشة مستقلة تظهر عليها شاشة العرض. التكرار: يعرض جهاز العرض ما يظهر على هذه الشاشة نفسها.
The controls on	أدوات التحكم على
The display on	شاشة العرض على
Show each screen's number	أظهر رقم كل شاشة
One screen: the projector shows the same as this screen, or it is not plugged in	شاشة واحدة: جهاز العرض يعرض ما على هذه الشاشة نفسها، أو أنه غير موصول
main screen	الشاشة الرئيسية
second screen	شاشة إضافية
Windows is changing the screens…	يغيّر ويندوز الشاشات الآن…
Windows' own:	اختصار ويندوز:
more in Settings	المزيد في الإعدادات
When the app starts	عند فتح البرنامج
Reference after the verse	الشاهد بعد الآية
Show it	اعرضه
About	عن البرنامج
. Free to share with other churches:	. مجاني، ويمكنك مشاركته مع كنائس أخرى:
Updates	التحديثات
Update by itself when a new version is out	يُحدِّث نفسه تلقائيًا عند صدور نسخة جديدة
Check now	تحقّق الآن
Restart now	أعد التشغيل الآن
Update now	حدّث الآن
for Mac	لأجهزة Mac
move the app into Applications, then open it from there	انقل البرنامج إلى مجلد Applications، ثم افتحه من هناك
this Mac user can't change the app	لا يستطيع هذا المستخدم على Mac تعديل البرنامج
this copy of the app is not signed	هذه النسخة من البرنامج غير موقّعة
there is no zip for this Mac in it	لا يوجد فيها ملف لهذا الـMac
it has no update package	لا توجد فيها حزمة تحديث
this is not the app as it is released	هذه ليست نسخة البرنامج كما صدرت
this folder is a git checkout: updated with git	هذا المجلد نسخة git: يُحدَّث عبر git
the app's folder can't be written to	لا يمكن الكتابة في مجلد البرنامج
updates go in by themselves in the desktop app	تُثبَّت التحديثات تلقائيًا في برنامج سطح المكتب
Open the download page	افتح صفحة التنزيل
Preview	المعاينة
Saved. Every display changes as you go.	تم الحفظ. تتغير كل الشاشات فورًا.
Phone remote	ريموت الموبايل
On a phone on the same Wi-Fi, open	من موبايل متصل بنفس شبكة الواي فاي، افتح
and enter the PIN	وأدخل الرقم السري
The first time, the phone warns about the address: choose	في المرة الأولى، سيحذّرك الموبايل من العنوان: اختر
From any network	من أي شبكة
For a phone on mobile data or another Wi-Fi. The link changes each time; no PIN needed.	لموبايل متصل بباقة الإنترنت أو بشبكة واي فاي أخرى. يتغير الرابط في كل مرة، ولا حاجة إلى رقم سري.
Scan it with the phone's camera.	امسحه بكاميرا الموبايل.
Copy link	انسخ الرابط
New link	رابط جديد
Ideas and problems	أفكار ومشكلات
Something not working, or an idea that would help?	هل هناك ما لا يعمل، أو لديك فكرة مفيدة؟
Write to the developer	راسل المبرمج
A problem	مشكلة
An idea	فكرة
The app's version and this PC's name go with it.	تُرسل معها نسخة البرنامج واسم هذا الكمبيوتر.
The words, as they are said	الكلام كما يُقال
(comes with the app)	(مرفق مع البرنامج)
Sending…	جارٍ الإرسال…
Write what happened, or your idea.	اكتب ما حدث، أو فكرتك.
Write your email address, so the developer can answer.	اكتب بريدك الإلكتروني ليتمكن المبرمج من الرد عليك.
A verse or hymn: يوحنا ٣ ١٦	آية أو ترنيمة: يوحنا ٣ ١٦
Hold to speak	اضغط مطولًا وتكلم
Hold to speak, then let go	اضغط مطولًا وتكلم، ثم اترك الزر
The song's slides	شرائح الترنيمة
What was on the screen before	ما كان على الشاشة من قبل
Clear the screen	امسح الشاشة
Show the newest verse found	اعرض أحدث آية عُثر عليها
The next item of the service plan	العنصر التالي في ترتيب الخدمة
Title (optional): Announcements	العنوان (اختياري): إعلانات
The words to show: an announcement, prayer points…	النص المراد عرضه: إعلان، أو طلبات صلاة…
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
Enter the PIN shown in Arabic Church Assistant, under Settings → Phone remote.	أدخل الرقم السري الظاهر في البرنامج، في الإعدادات ← ريموت الموبايل.
PIN	الرقم السري
Connect	اتصل
The phone shows and moves what is on the projector: verses, song slides, videos and messages.	من الموبايل تعرض ما على جهاز العرض وتتحكم فيه: الآيات، وشرائح الترانيم، والفيديوهات، والرسائل.
Works on the church Wi-Fi, or from any network with the link from the QR code.	يعمل على شبكة الواي فاي في الكنيسة، أو من أي شبكة عبر الرابط الموجود في رمز QR.
A verse or a hymn to show	آية أو ترنيمة لعرضها
On the screen	على الشاشة
Playing	قيد التشغيل
Quieter	اخفض الصوت
Louder	ارفع الصوت
Stop	إيقاف
Newest	الأحدث
Found while listening	عُثر عليها أثناء الاستماع
See all	عرض الكل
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
Your playlists and the video database	قوائمك وقاعدة بيانات الفيديوهات
Find a hymn	ابحث عن ترنيمة
From the video database	من قاعدة بيانات الفيديوهات
How to say it	كيف تقولها
It follows the screen: a new slide or verse comes in by itself.	يتابع الشاشة: تظهر الشريحة أو الآية الجديدة تلقائيًا.
Translate all	ترجم الكل
Previous	السابق
Screen	الشاشة
Translate	ترجمة
Show fewer	عرض أقل
Choose the verse	اختر الآية
Add to the plan	أضف إلى الترتيب
Added to the plan	أُضيفت إلى الترتيب
Connected	متصل
The screen is clear	الشاشة فارغة
Listening. Tap to stop.	يستمع. انقر للإيقاف.
Not listening. Tap to start.	لا يستمع. انقر للبدء.
Hold is off. Tap to stop the screen changing by itself.	الانتظار غير مفعّل. انقر لمنع الشاشة من التغيّر تلقائيًا.
Hold is on: nothing goes up by itself. Tap to turn it off.	الانتظار مفعّل: لا يُعرض شيء تلقائيًا. انقر لإلغائه.
: its free plan gives up to 3 of them. Add them to your API.Bible app and paste its key here.	: باقته المجانية تتيح حتى ٣ منها. أضفها إلى تطبيقك في API.Bible والصق مفتاحه هنا.
Ready	جاهز
Not installed	غير مثبّت
Stopped	متوقف
Starting…	جارٍ البدء…
Loading the model…	جارٍ تحميل النموذج…
No speech model	لا يوجد نموذج للتعرّف على الكلام
Problem	مشكلة
🎤 Windows default microphone	🎤 ميكروفون Windows الافتراضي
the model on this PC	النموذج على هذا الكمبيوتر
free	مجاني
offline	دون إنترنت
Online	عبر الإنترنت
Check again	تحقّق مرة أخرى
at the last word	عند الكلمة الأخيرة
as its words begin	عند بداية كلماتها
Turn off	إيقاف
No playlists yet.	لا توجد قوائم بعد.
Classic Naskh, very readable (default)	نسخ كلاسيكي، واضح جدًا (الافتراضي)
Traditional book style	بأسلوب الكتب التقليدية
Traditional, large letters	تقليدي، حروف كبيرة
Modern, clean	حديث وبسيط
Modern, light	حديث، خفيف
Modern, wide	حديث، عريض
Geometric Kufi	كوفي هندسي
This is the newest version.	هذه أحدث نسخة.
Paste the new key	الصق المفتاح الجديد
Remove	إزالة
Close settings	أغلق الإعدادات
Looking for a new version…	جارٍ البحث عن نسخة جديدة…
Restarting…	جارٍ إعادة التشغيل…
Could not read the list.	تعذّرت قراءة القائمة.
Testing…	جارٍ الاختبار…
Asking API.Bible…	جارٍ الاتصال بـAPI.Bible…
Refreshing…	جارٍ التحديث…
Only on the PC the app runs on.	فقط على الكمبيوتر الذي يعمل عليه البرنامج.
On. The link changes when the app restarts (scan again then).	مفعّل. يتغير الرابط عند إعادة تشغيل البرنامج (امسحه مرة أخرى حينها).
Opening a new address…	جارٍ فتح عنوان جديد…
Copied	تم النسخ
Follow along on your phone	تابع على موبايلك
Share	مشاركة
On screen	على الشاشة
QR code for this page	رمز QR لهذه الصفحة
Scan it with the phone's camera.	امسحه بكاميرا الموبايل.
Scan it with the phone's camera. It works on any network.	امسحه بكاميرا الموبايل. يعمل على أي شبكة.
Scan it with the phone's camera. It works on the church Wi-Fi.	امسحه بكاميرا الموبايل. يعمل على شبكة الواي فاي في الكنيسة.
Link copied	تم نسخ الرابط
Nothing found.	لا توجد نتائج.
Searching YouTube…	جارٍ البحث في يوتيوب…
Verse on the screen	آية على الشاشة
Song on the screen	ترنيمة على الشاشة
PowerPoint	باوربوينت
Find a presentation	ابحث عن عرض تقديمي
Searching this computer…	يجري البحث في هذا الكمبيوتر…
No presentation has that.	لا يوجد عرض تقديمي بهذا الاسم.
No presentations were found on this computer.	لا توجد عروض تقديمية على هذا الكمبيوتر.
Show more	عرض المزيد
Files	الملفات
Slides	الشرائح
1 slide	شريحة واحدة
Hidden slide	شريحة مخفية
Clicker	التنقل بين الشرائح
Use this phone as a clicker	تنقّل بين الشرائح بهذا الموبايل
The next and previous buttons of earphones, and those on the locked phone, move the slides too.	يمكن أيضًا التنقل بين الشرائح بزري «التالي» و«السابق» في سماعات الأذن أو على شاشة قفل الموبايل.
Last slide	الشريحة الأخيرة
That was the last slide	هذه هي الشريحة الأخيرة
This is the first slide	هذه هي الشريحة الأولى
Show again	اعرض مجددًا
Not on the screen yet. Next shows it.	لم تُعرض على الشاشة بعد. يعرضها «التالي».
The screen is clear. Back shows this slide again.	الشاشة فارغة. يعيد «رجوع» عرض هذه الشريحة.
Something else is on the screen. Back shows this slide again.	يُعرض شيء آخر على الشاشة. يعيد «رجوع» عرض هذه الشريحة.
There is no such slide.	لا توجد شريحة بهذا الرقم.
This file is no longer there.	هذا الملف لم يعد موجودًا.
This file is not a presentation that can be read.	هذا الملف ليس عرضًا تقديميًا يمكن قراءته.
This presentation is damaged: its file ends too soon.	هذا العرض تالف: الملف غير مكتمل.
This presentation is damaged and cannot be read.	هذا العرض التقديمي تالف ولا يمكن قراءته.
This presentation is protected with a password.	هذا العرض التقديمي محمي بكلمة مرور.
This presentation could not be read.	تعذّرت قراءة هذا العرض التقديمي.
This slide could not be drawn.	تعذّر رسم هذه الشريحة.
This Keynote file is from an old Keynote. In Keynote, export it as PowerPoint (File, Export To).	هذا الملف من إصدار قديم من Keynote. صدّره من Keynote بصيغة PowerPoint (ملف، تصدير إلى).
This Keynote file has no pictures of its slides in it. In Keynote, export it as PowerPoint (File, Export To).	لا يحتوي ملف Keynote هذا على صور لشرائحه. صدّره من Keynote بصيغة PowerPoint (ملف، تصدير إلى).
Song lyrics	كلمات ترنيمة
Hymn · video	ترنيمة · فيديو
A video is playing	يُعرض فيديو
A picture is showing	تُعرض صورة
Nothing to translate	لا يوجد ما يُترجم
Being said	يُقال الآن
Enter the PIN first.	أدخل الرقم السري أولًا.
Link expired	انتهت صلاحية الرابط
Wrong PIN	الرقم السري غير صحيح
Hymn named	ذُكر اسمها
Asked for on the phone	طُلبت من الموبايل
Heard sung	سُمعت أثناء الترنيم
From your playlists · it started by itself	من قوائمك · بدأت تلقائيًا
From your playlists · heard	من قوائمك · سُمعت
Show this verse instead	اعرض هذه الآية بدلًا منها
The message is on the screen	الرسالة على الشاشة
Add them from this phone, tap one to show it	أضفها من هذا الموبايل، واضغط على صورة لعرضها
Add pictures from this phone	أضف صورًا من هذا الموبايل
No pictures yet. Add some from this phone.	لا توجد صور بعد. أضف بعضها من هذا الموبايل.
Added to the pictures	أُضيفت إلى الصور
The picture is on the screen	الصورة معروضة على الشاشة
That picture is not there any more.	هذه الصورة لم تعد موجودة.
Hold is on: nothing goes up by itself	الانتظار مفعّل: لا يُعرض شيء تلقائيًا
Hold is off	الانتظار غير مفعّل
Stopped listening	توقف الاستماع
Play now	شغّل الآن
In plan	في الترتيب
Removed from the plan	أُزيلت من الترتيب
Already in your videos	موجود بالفعل في فيديوهاتك
Added to your videos	أُضيف إلى فيديوهاتك
Not in your playlists.	ليست في قوائمك.
No videos yet.	لا توجد فيديوهات بعد.
When a song, a verse or a message is on the screen, its words come here with their translation.	عندما تكون على الشاشة ترنيمة أو آية أو رسالة، يظهر نصها هنا مع ترجمته.
Not listening right now: what is said comes here while the church computer listens.	لا يستمع الآن: يظهر هنا ما يُقال عندما يستمع كمبيوتر الكنيسة.
Not listening: what is said comes here while Arabic Church Assistant listens (Listen, at the top).	لا يستمع: يظهر هنا ما يُقال عندما يستمع البرنامج (زر الاستماع في الأعلى).
Listening… what is said comes here.	يستمع… سيظهر هنا ما يُقال.
Try again	أعد المحاولة
Press Enter to show it on the screen.	اضغط Enter لعرضها على الشاشة.
No book by that name.	لا يوجد سفر بهذا الاسم.
Microphone ready. Now hold the button while you speak.	الميكروفون جاهز. الآن اضغط على الزر مطولًا أثناء الكلام.
Listening… let go to send	يستمع… اترك الزر للإرسال
Say a verse («يوحنا ٣ ١٦») or a hymn title	قل آية («يوحنا ٣ ١٦») أو اسم ترنيمة
Keep holding the microphone button while you speak.	استمر في الضغط على زر الميكروفون أثناء الكلام.
Scan the QR code in Arabic Church Assistant, under Settings → Phone remote.	امسح رمز QR الموجود في البرنامج، في الإعدادات ← ريموت الموبايل.
Viewer	صفحة المتابعة
For anyone in church: what is on the screen and what is said, in English. No PIN, and it changes nothing.	لأي شخص في الكنيسة: ما على الشاشة وما يُقال، بالإنجليزية. دون رقم سري، ولا يغيّر شيئًا.
QR code for the viewer	رمز QR لصفحة المتابعة
Works on any network while "From any network" is on.	تعمل على أي شبكة طالما «من أي شبكة» مفعّل.
Works on the church Wi-Fi. Turn on "From any network" for a link that works anywhere.	تعمل على شبكة الواي فاي في الكنيسة. فعّل «من أي شبكة» للحصول على رابط يعمل من أي مكان.
no sound for a few seconds	لا يوجد صوت منذ بضع ثوانٍ
it stopped	توقف
Windows default microphone	ميكروفون Windows الافتراضي
Sent to the console.	أُرسلت إلى البرنامج.
The verse	الآية
Type the message first	اكتب الرسالة أولًا
Tutorial	الشرح
What the app does and where to ask for help	ماذا يفعل البرنامج، وأين تطلب المساعدة
Show the tutorial again	اعرض الشرح مرة أخرى
Soniox hears much better than Google’s speech recognition	يسمع Soniox أفضل بكثير من Google
, and understands Arabic and English at once, but costs 12 cents an hour.	، ويفهم العربية والإنجليزية معًا، لكنه يكلّف ١٢ سنتًا في الساعة.
Need help setting up Soniox? Press here	تحتاج إلى مساعدة في إعداد Soniox؟ اضغط هنا
Translate into	الترجمة إلى
On the right	على اليمين
Settings sections	أقسام الإعدادات
Preview, ideas and phones	المعاينة والأفكار والموبايلات
Fold	إغلاق
Open	افتح
Open all	افتح الكل
Off	غير مفعّل
Auto	تلقائي
The app’s menus and help, and the tutorial.	لغة البرنامج، والشرح.
The app’s menus, buttons and help.	قوائم البرنامج وأزراره وشرحه.
What the app does and where to ask for help.	ماذا يفعل البرنامج، وأين تطلب المساعدة.
How the app hears the service.	كيف يسمع البرنامج الخدمة.
Hide its log	إخفاء السجل
Free	مجاني
Offline	دون إنترنت
Hears best	الأفضل في السمع
Google’s speech recognition. Needs Google Chrome.	خدمة التعرّف على الكلام من Google. تحتاج إلى Google Chrome.
Sameh's AI Speech Model, trained on Arabic and English church sermons, Bible readings and worship, runs on most PCs of the last 10 years and on Macs (6 GB of memory). About a 0.3 GB download.	يعمل نموذج سامح للكلام بالذكاء الاصطناعي، المدرَّب على العظات وقراءات الكتاب المقدس والترانيم في الكنائس بالعربية والإنجليزية، على أغلب أجهزة الكمبيوتر من السنوات العشر الأخيرة وعلى أجهزة Mac (بذاكرة ٦ جيجابايت). تنزيله نحو ٠٫٣ جيجابايت.
Arabic and English, also mixed.	العربية والإنجليزية، ومعًا أيضًا.
About $0.12 an hour	نحو ١٢ سنتًا في الساعة
Soniox key	مفتاح Soniox
It stays on this PC, and goes only to Soniox.	يبقى على هذا الكمبيوتر، ولا يُرسل إلا إلى Soniox.
It hears them better. About a third of a cent each time listening starts.	ليسمعها بشكل أفضل. نحو ثلث سنت في كل مرة يبدأ فيها الاستماع.
Need help with Soniox?	تحتاج إلى مساعدة في Soniox؟
The steps, with pictures of Soniox’s site.	الخطوات، مع صور من موقع Soniox.
Open the steps	افتح الخطوات
Speech model	نموذج الكلام
Listen for the words on the screen	الاستماع إلى الكلمات المعروضة على الشاشة
It hears the songs and verses shown better.	يسمع الترانيم والآيات المعروضة بشكل أفضل.
How strongly	مدى القوة
Speak and watch its bar move. Best: a feed from the sound desk. To test with a recording: the console's microphone menu →	تكلّم وراقب حركة الشريط. الأفضل: خط مباشر من مكسر الصوت. للتجربة بتسجيل: قائمة الميكروفون في البرنامج ←
Microphones	الميكروفونات
This PC's sound — a video, Zoom, a stream	صوت هذا الكمبيوتر — فيديو، أو Zoom، أو بث
Language and timing	اللغة والتوقيت
Make a quiet microphone louder, for listening and for the recording.	ارفع صوت الميكروفون الضعيف، للاستماع وللتسجيل.
Kept on this PC. Each service’s history (what was heard and shown) and the logs (60 days) are always kept.	محفوظة على هذا الكمبيوتر. يُحفظ دائمًا سجل كل خدمة (ما سُمع وما عُرض) وملفات السجل (٦٠ يومًا).
About 11 MB an hour.	نحو 11 ميجابايت في الساعة.
Keep the recordings for	احتفظ بالتسجيلات لمدة
week	أسبوع
weeks	أسابيع
Weeks	الأسابيع
Fewer weeks	أسابيع أقل
More weeks	أسابيع أكثر
Helps the developer find what the app missed.	تساعد المبرمج على معرفة ما فات البرنامج.
Open a folder	افتح مجلدًا
Logs	ملفات السجل
Recordings	التسجيلات
The English under the Arabic, and English quotes.	الإنجليزية تحت العربية، والاقتباسات الإنجليزية.
Under the Arabic. Its initials show after each verse.	تحت العربية. يظهر اختصار الترجمة بعد كل آية.
Found in any translation, and shown as the Arabic verse with the English under it.	يُعثر عليها في أي ترجمة، وتُعرض الآية بالعربية وتحتها الإنجليزية.
Keys for more translations	مفاتيح لترجمات أخرى
ESV key	مفتاح ESV
What goes on the screen by itself, without a click.	ما يظهر على الشاشة تلقائيًا دون نقر.
Verses	الآيات
A reference that is said, like «يوحنا ٣: ١٦», goes up by itself.	يظهر الشاهد المذكور، مثل «يوحنا ٣: ١٦»، تلقائيًا.
The next verse goes up when it is read.	تظهر الآية التالية عند قراءتها.
Move on as each verse ends	انتقل مع نهاية كل آية
How early	مدى التقديم
0 waits for the last word; 1 s is about two words before it.	٠ ينتظر الكلمة الأخيرة؛ و١ ث نحو كلمتين قبلها.
«العدد اللي بعده» or “next verse” moves to the next or the previous verse. A bare «اللي بعده» counts only during a reading.	تنقلك «العدد اللي بعده» أو “next verse” إلى الآية التالية أو السابقة. أما «اللي بعده» وحدها فلا تُحتسب إلا أثناء القراءة.
Songs	الترانيم
Off by default	مُعطَّل في البداية
While a song’s words are on the screen, the slide being sung goes up. Off: the slides move with ← → or a click.	أثناء عرض كلمات الترنيمة على الشاشة، تظهر الشريحة التي تُرنَّم. عند تعطيله: تتحرك الشرائح بـ ← → أو بنقرة.
When the next slide goes up	متى تظهر الشريحة التالية
It keeps time with the music, even when the words are not heard.	يواكب إيقاع الموسيقى، حتى إن لم تُسمع الكلمات.
Quotes	الاقتباسات
A verse quoted without its reference makes a card.	الآية المقتبسة دون شاهدها تظهر في بطاقة.
Only clear quotes go up by themselves: about 6 words of the verse in a row. A few words can point to the wrong verse.	لا تظهر تلقائيًا إلا الاقتباسات الواضحة: نحو ٦ كلمات متتالية من الآية. فقد تشير كلمات قليلة إلى آية خاطئة.
Said every service, so they are not taken as quotes: «باسم الآب والابن والروح القدس» should not bring up Matthew 28:19.	تُقال في كل خدمة، فلا تُحتسب اقتباسات: لا ينبغي أن تُظهر «باسم الآب والابن والروح القدس» متى ٢٨: ١٩.
Change the list	عدّل القائمة
Each is known by its first five words.	تُعرف كل منها من كلماتها الخمس الأولى.
Clear this list	امسح هذه القائمة
Hymn titles said in the service, and their videos.	أسماء الترانيم التي تُذكر في الخدمة، وفيديوهاتها.
Add a playlist	أضف قائمة تشغيل
A YouTube playlist, or a single video. Saved on this PC.	قائمة تشغيل من يوتيوب، أو فيديو واحد. تُحفظ على هذا الكمبيوتر.
Hymn titles	أسماء الترانيم
How verses and songs look. The preview on the right follows each change.	شكل الآيات والترانيم. تتغير المعاينة على اليمين مع كل تعديل.
Text	النص
The vowel marks over and under the letters.	الحركات فوق الحروف وتحتها.
Look	الشكل
Effect	التأثير
How one verse gives way to the next.	كيف تفسح الآية المجال للتي تليها.
See it	شاهده
Plays the change in the preview on the right.	يعرض الحركة في المعاينة على اليمين.
Where the display opens, and what it shows after a verse.	أين تُفتح شاشة العرض، وما الذي تعرضه بعد الآية.
Open the display when the app starts	افتح شاشة العرض عند فتح البرنامج
«يوحنا ٣: ١٦» at the end of each verse.	«يوحنا ٣: ١٦» في نهاية كل آية.
Cast to a TV	اعرض على التلفزيون
Chromecast or a smart TV	Chromecast أو تلفزيون ذكي
Opens the display in Chrome or Edge, which send it to a Chromecast or a TV on the same Wi-Fi. Keep that window open while it casts.	يفتح شاشة العرض في Chrome أو Edge، ويرسلانها إلى Chromecast أو تلفزيون على شبكة الواي فاي نفسها. أبقِ تلك النافذة مفتوحة طوال الإرسال.
Cast the display	أرسل شاشة العرض إلى التلفزيون
A TV that takes a screen without a cable	تلفزيون يستقبل الشاشة دون كابل
On a Mac: Control Centre → Screen Mirroring → the Apple TV or AirPlay TV, then Use As Separate Display. Then pick it under Show the display on.	على Mac: مركز التحكم ← Screen Mirroring ← Apple TV أو تلفزيون AirPlay، ثم «Use As Separate Display». بعد ذلك اختره من «افتح شاشة العرض على».
On Windows: press Windows + K and pick the TV, then press Windows + P and choose Extend. Then pick it under Show the display on.	على Windows: اضغط Windows + K واختر التلفزيون، ثم اضغط Windows + P واختر «Extend». بعد ذلك اختره من «افتح شاشة العرض على».
The version, updates, and who made the app.	النسخة، والتحديثات، ومن أعدّ البرنامج.
. Free to share with other churches.	. مجاني، ويمكنك مشاركته مع كنائس أخرى.
The app’s page ↗	صفحة البرنامج ↗
It downloads in the background, and goes in when the app is idle or at the next start.	يُنزَّل في الخلفية، ويُثبَّت عندما يكون البرنامج غير مشغول أو عند فتحه في المرة القادمة.
Check for updates	ابحث عن تحديثات
✓ Saved.	✓ تم الحفظ.
Every display changes as you go.	تتغير كل شاشات العرض فورًا.
Something not working, or an idea that would help? It goes straight to the developer.	هل هناك ما لا يعمل، أو لديك فكرة مفيدة؟ تصل مباشرة إلى المبرمج.
What happened? What was said, and what came up (or didn’t)?	ماذا حدث؟ ما الذي قيل، وما الذي ظهر (أو لم يظهر)؟
What would help?	ما الذي قد يساعد؟
What to tell the developer	ما الذي تريد قوله للمبرمج
with a PIN	برقم سري
no PIN	دون رقم سري
For whoever runs the screen: verses, songs, the next slide, videos and messages.	للمسؤول عن الشاشة: الآيات، والترانيم، والشريحة التالية، والفيديوهات، والرسائل.
Advanced → Proceed	Advanced ← Proceed (خيارات متقدمة ← متابعة)
Scan it to follow along	امسحه للمتابعة
For anyone in church: what is on the screen and what is said, translated as it is said. It changes nothing.	لأي شخص في الكنيسة: ما على الشاشة وما يُقال، مترجمًا أثناء قوله. ولا يغيّر شيئًا.
Its link	رابطها
Show it on the screen	اعرضه على الشاشة
It is on the screen	ظهر على الشاشة
A big code on the display, for anyone in church to scan. Also in the console: Images → Display links.	رمز كبير على شاشة العرض، يمكن لأي شخص في الكنيسة مسحه. ويوجد أيضًا في البرنامج: الصور ← روابط على الشاشة.
Live translation in 21 languages	ترجمة مباشرة إلى ٢١ لغة
Each phone picks its own.	يختار كل موبايل لغته.
+ 13 more	+ ١٣ لغة أخرى
Display links	روابط على الشاشة
A QR code on the screen that anyone can scan	رمز QR على الشاشة يمكن لأي شخص مسحه
Pictures	الصور المحفوظة
Show its QR code on the screen	اعرض رمزها على الشاشة
This PC is not on a network	هذا الكمبيوتر غير متصل بشبكة
Viewer: follow along on a phone	صفحة المتابعة: تابع من الموبايل
Works on any network	تعمل من أي شبكة
Works on the church Wi-Fi	تعمل على شبكة الواي فاي في الكنيسة
QR code on the screen	رمز QR على الشاشة
QR code	رمز QR
The viewer’s QR code	رمز صفحة المتابعة
as it is sung	مع الترنيم تمامًا
Verse	آية
Video	فيديو
Found	عُثر عليها
no video found yet	لم يُعثر على فيديو بعد
not in your playlists	ليست في قوائمك
The video database has nothing by that name.	لا يوجد في قاعدة بيانات الفيديوهات شيء بهذا الاسم.
Nothing in the video database begins exactly like that. The nearest: press Play if it is the one.	لا يوجد في قاعدة بيانات الفيديوهات ما يبدأ بهذا تمامًا. الأقرب إليه: اضغط «شغّل» إن كان هو المطلوب.
The video database has it: press Play on the one you want.	موجودة في قاعدة بيانات الفيديوهات: اضغط «شغّل» على ما تريده.
From the chorus	من القرار
Quit Arabic Church Assistant?	هل تريد إغلاق Arabic Church Assistant؟
Arabic Church Assistant is listening. Stop listening and quit?	يستمع Arabic Church Assistant الآن. هل تريد إيقاف الاستماع والإغلاق؟
The display window and the display links (OBS, other PCs) close too.	ستُغلق أيضًا نافذة شاشة العرض وروابطها (OBS، والكمبيوترات الأخرى).
Stop and quit	أوقف وأغلق
Quit	إغلاق
Cast the display to a TV	أرسل شاشة العرض إلى تلفزيون
The verses, songs and pictures on a TV with no cable: a Chromecast, a smart TV or a wireless screen.	الآيات والترانيم والصور على تلفزيون دون كابل: Chromecast أو تلفزيون ذكي أو شاشة لاسلكية.
Chromecast, Google TV, or a TV with Chromecast built in	Chromecast أو Google TV أو تلفزيون مزوّد بـChromecast
The TV and this PC need to be on the same Wi-Fi.	يجب أن يكون التلفزيون وهذا الكمبيوتر على شبكة الواي فاي نفسها.
Choose the TV	اختر التلفزيون
Stop casting	أوقف الإرسال
Keep this page open while you cast.	أبقِ هذه الصفحة مفتوحة طوال الإرسال.
This browser cannot cast by itself. Open this page in Google Chrome or Microsoft Edge, or use the next way.	لا يستطيع هذا المتصفح الإرسال بنفسه. افتح هذه الصفحة في Google Chrome أو Microsoft Edge، أو استخدم الطريقة التالية.
Casting: the TV shows the display.	جارٍ الإرسال: يعرض التلفزيون شاشة العرض.
Connecting to the TV…	جارٍ الاتصال بالتلفزيون…
Stopped casting.	توقف الإرسال.
A TV is ready.	يوجد تلفزيون جاهز.
No TV found yet. It shows up here when it is on and on the same Wi-Fi.	لم يُعثر على تلفزيون بعد. سيظهر هنا عندما يكون مشغّلًا وعلى شبكة الواي فاي نفسها.
No TV was chosen.	لم يُختر تلفزيون.
No TV was found. Check that it is on and on the same Wi-Fi, or use the next way.	لم يُعثر على تلفزيون. تأكد من أنه مشغّل وعلى شبكة الواي فاي نفسها، أو استخدم الطريقة التالية.
Cast a tab from Chrome or Edge	أرسل تبويبًا من Chrome أو Edge
Open the display in a new tab	افتح شاشة العرض في تبويب جديد
In that tab, open the browser’s menu (⋮ or …) and choose	في ذلك التبويب، افتح قائمة المتصفح (⋮ أو …) واختر
Cast…	إرسال… (Cast…)
In Chrome it is under	في Chrome تجده تحت
Cast, save and share	إرسال وحفظ ومشاركة (Cast, save and share)
Choose the TV. Keep that tab open while you cast.	اختر التلفزيون. أبقِ ذلك التبويب مفتوحًا طوال الإرسال.
A TV or adapter that takes a screen without a cable	تلفزيون أو محوّل يستقبل الشاشة دون كابل
and choose the TV (Miracast: many smart TVs and wireless display adapters).	واختر التلفزيون (Miracast: كثير من التلفزيونات الذكية ومحوّلات العرض اللاسلكية).
and choose	واختار
Extend	توسيع (Extend)
, so the TV is a second screen.	، ليصبح التلفزيون شاشة ثانية.
In Settings → Display screen, choose the TV. The display opens there.	في الإعدادات ← شاشة العرض، اختر التلفزيون. ستُفتح شاشة العرض عليه.
Open Control Center, choose	افتح مركز التحكم، واختر
Screen Mirroring	انعكاس الشاشة (Screen Mirroring)
, then the Apple TV or AirPlay TV.	، ثم Apple TV أو تلفزيون AirPlay.
Choose	اختر
Use As Separate Display	استخدام كشاشة منفصلة (Use As Separate Display)
A smart TV with a web browser	تلفزيون ذكي به متصفح
Open this address in the TV’s browser, on the same Wi-Fi as this PC:	افتح هذا العنوان في متصفح التلفزيون، على شبكة الواي فاي نفسها التي يتصل بها هذا الكمبيوتر:
Then make it full screen in the TV’s browser.	ثم اجعله يملأ الشاشة في متصفح التلفزيون.
This PC is not on a network right now.	هذا الكمبيوتر غير متصل بشبكة الآن.
The viewer’s QR code is showing	رمز صفحة المتابعة معروض على الشاشة
The QR code for adding pictures is showing	رمز إضافة الصور معروض على الشاشة
Picture on the screen	صورة على الشاشة
Share your photos with the church	شارك صورك مع الكنيسة
Choose them from your photos. What goes on the screen is chosen on the church’s computer.	اخترها من صورك. ما يُعرض على الشاشة يُختار على كمبيوتر الكنيسة.
Choose from your photos	اختر من صورك
Add more photos	أضف صورًا أخرى
Only photos from your library can be added.	يمكن إضافة الصور المحفوظة على موبايلك فقط.
Choose them from your photos. Everyone who opens this page sees them and can download them.	اخترها من صورك. كل من يفتح هذه الصفحة يراها ويستطيع تنزيلها.
They are added to Images there. Everyone who opens this page sees them and can download them.	تُضاف إلى الصور في البرنامج. كل من يفتح هذه الصفحة يراها ويستطيع تنزيلها.
Your photos	صورك
Photos from others	صور الآخرين
Other photos from today	صور أخرى من اليوم
Other photos	صور أخرى
None yet. New ones show here by themselves.	لا توجد صور بعد. تظهر الصور الجديدة هنا تلقائيًا.
Download all	تنزيل الكل
Download	تنزيل
They could not be downloaded. Try again.	تعذّر تنزيلها. حاول مرة أخرى.
They could not be saved. Open a photo and download it there.	تعذّر حفظها. افتح كل صورة ونزّلها من هناك.
They are in your gallery, under Downloads.	ستجدها في معرض الصور، ضمن التنزيلات.
They are in the Downloads folder.	ستجدها في مجلد التنزيلات.
The photo is saved	حُفظت الصورة
Getting it…	جارٍ تنزيلها…
Save to Photos	حفظ في الصور
Then choose “Save Image”.	ثم اختر «حفظ الصورة».
Press and hold the photo, then choose “Save to Photos”.	اضغط مطولًا على الصورة، ثم اختر «حفظ في الصور».
Photo	صورة
Open the photo	افتح الصورة
Previous photo	الصورة السابقة
Next photo	الصورة التالية
The first 30 are being sent. Then choose the others.	تُرسل أول 30 صورة. اختر الباقي بعدها.
The church’s computer has no room for more pictures.	لا يتسع كمبيوتر الكنيسة لمزيد من الصور.
There is no such link.	لا يوجد رابط بهذا الاسم.
This PC is not on a network, so no phone can open the viewer. Connect it to the church Wi-Fi, or turn on "From any network" in Settings → Phone remote.	هذا الكمبيوتر غير متصل بشبكة، فلا يستطيع أي موبايل فتح صفحة المتابعة. صِله بشبكة الواي فاي في الكنيسة، أو فعّل «من أي شبكة» في الإعدادات ← ريموت الموبايل.
A book or a verse… يوحنا ٣: ١٦ · John 3:16	ابحث عن سفر أو آية… يوحنا ٣: ١٦
Enter opens it, the verse ready to show	اضغط Enter لفتحه، والآية جاهزة للعرض
Enter opens the chapter	اضغط Enter لفتح الأصحاح
This slide	هذه الشريحة
Heard in the chorus	سُمعت في القرار
Play this video	شغّل هذا الفيديو
Next (→)	التالي (→)
Next in the plan (N)	التالي في الترتيب (N)
What comes next	ما يأتي بعد ذلك
Cast to a TV or another device	اعرض على تلفزيون أو جهاز آخر
A Chromecast, a smart TV, or a TV that takes a screen without a cable.	جهاز Chromecast، أو تلفزيون ذكي، أو تلفزيون يستقبل الشاشة دون كابل.
Cast…	اعرض على التلفزيون…
Cast the display to a TV or another device	اعرض شاشة العرض على تلفزيون أو جهاز آخر
Chromecast, smart TV, wireless display	جهاز Chromecast، أو تلفزيون ذكي، أو شاشة لاسلكية
The display on a TV or another device	شاشة العرض على تلفزيون أو جهاز آخر
Anyone in church can follow on a phone	يمكن لأي شخص في الكنيسة المتابعة من الموبايل
Its QR code on the screen	رمزها على الشاشة
The newest first, each once. Click one to put it back on the screen.	الأحدث أولًا، وكل عنصر مرة واحدة. انقر على أي منها لإعادته إلى الشاشة.
Put it back on the screen	أعدها إلى الشاشة
Put it back on the screen, from its first slide	أعدها إلى الشاشة من الشريحة الأولى
Put it back on the screen, whole	أعدها إلى الشاشة كاملة
This PC can listen by itself	يستطيع هذا الكمبيوتر الاستماع بنفسه
This Mac can listen by itself	يستطيع جهاز Mac هذا الاستماع بنفسه
Downloading the speech model	جارٍ تنزيل نموذج الكلام
The speech model is ready	نموذج الكلام جاهز
The speech model did not download	لم يُنزَّل نموذج الكلام
Downloading the model	جارٍ تنزيل النموذج
Getting the speech engine ready	جارٍ تجهيز محرك الكلام
Keep using Google	الاستمرار مع Google
Hide	إخفاء
The download stopped.	توقف التنزيل.
Sameh's AI Speech Model runs here	يعمل عليه نموذج سامح للكلام بالذكاء الاصطناعي
Sameh's AI Speech Model can run here, and downloads by itself	يمكن أن يعمل عليه نموذج سامح للكلام بالذكاء الاصطناعي، ويُنزَّل تلقائيًا
Google until it is downloaded	Google إلى أن يكتمل التنزيل
a processor without AVX2 instructions (a Celeron, Pentium or Atom, or an older one)	معالج لا يدعم AVX2 ‏(Celeron أو Pentium أو Atom، أو معالج أقدم)
Sameh's AI Speech Model was too slow on this PC	كان نموذج سامح للكلام بالذكاء الاصطناعي بطيئًا على هذا الكمبيوتر
Sameh's AI Speech Model was too slow on this Mac	كان نموذج سامح للكلام بالذكاء الاصطناعي بطيئًا على جهاز Mac هذا
Downloading Sameh's AI Speech Model…	جارٍ تنزيل نموذج سامح للكلام بالذكاء الاصطناعي…
Sameh's AI Speech Model is not on this PC yet.	نموذج سامح للكلام بالذكاء الاصطناعي ليس على هذا الكمبيوتر بعد.
Sameh's AI Speech Model is not on this Mac yet.	نموذج سامح للكلام بالذكاء الاصطناعي ليس على جهاز Mac هذا بعد.
About 0.3 GB. Google listens meanwhile.	حجمه نحو ٠٫٣ جيجابايت، ويتولى Google الاستماع إلى أن يكتمل.
Add pictures — Arabic Church Assistant	إضافة صور — Arabic Church Assistant
Add pictures	إضافة صور
Connecting…	جارٍ الاتصال…
Link ended	انتهى الرابط
Send pictures to the church’s computer	أرسل صورًا إلى كمبيوتر الكنيسة
They are added to Images there. What goes on the screen is chosen on the computer.	تُضاف إلى الصور في البرنامج، ويُختار ما يُعرض على الشاشة من الكمبيوتر.
Choose pictures	اختر صورًا
Add more pictures	أضف صورًا أخرى
You can add more, or close this page.	يمكنك إضافة المزيد، أو إغلاق هذه الصفحة.
Not sent	لم تُرسَل
The picture is added	أُضيفت الصورة
This link has ended. Scan the QR code again.	انتهى هذا الرابط. امسح رمز QR مرة أخرى.
This link has ended. Scan the QR code in the Images tab again.	انتهى هذا الرابط. امسح رمز QR مرة أخرى من قسم الصور في البرنامج.
Phone microphone — Arabic Church Assistant	ميكروفون الموبايل — Arabic Church Assistant
Phone microphone	ميكروفون الموبايل
This phone as the church’s microphone	هذا الموبايل ميكروفون للكنيسة
The computer listens to it, and finds the verses and the songs.	يستمع إليه الكمبيوتر، ويجد الآيات والترانيم.
Use this phone’s microphone	استخدم ميكروفون هذا الموبايل
Allow the microphone…	اسمح باستخدام الميكروفون…
What it understood last	آخر ما فهمه
Keep this page open, and the phone near whoever speaks.	اترك هذه الصفحة مفتوحة، والموبايل قريبًا ممن يتكلم.
You can turn this phone’s screen off. The microphone goes on.	يمكنك إطفاء شاشة هذا الموبايل، ويستمر الميكروفون في العمل.
Leave this phone’s screen on: when it goes off, the microphone stops.	اترك شاشة هذا الموبايل مضاءة: يتوقف الميكروفون عند إطفائها.
Make the screen black	اجعل الشاشة سوداء
The microphone is on. Tap twice to see the page.	الميكروفون يعمل. انقر مرتين لإظهار الصفحة.
The microphone was silent while the screen was off.	لم يلتقط الميكروفون أي صوت أثناء إطفاء الشاشة.
No sound comes from this phone’s microphone. It may be turned off in the phone’s settings, or in use by another app.	لا يصل صوت من ميكروفون هذا الموبايل. قد يكون موقوفًا في إعدادات الموبايل، أو يستخدمه تطبيق آخر.
The computer is listening	الكمبيوتر يستمع
The computer is not listening now	الكمبيوتر لا يستمع الآن
The computer is getting ready…	الكمبيوتر يستعد…
The computer’s speech engine has a problem	توجد مشكلة في محرك الكلام على الكمبيوتر
Connecting to the computer…	جارٍ الاتصال بالكمبيوتر…
No connection. Trying again…	لا يوجد اتصال. تُعاد المحاولة…
Waiting	في الانتظار
Waiting for the other phone	في انتظار الموبايل الآخر
Another phone is the microphone now. This one takes over when it stops, or 10 seconds after it is gone.	الميكروفون الآن موبايل آخر. يبدأ هذا الموبايل عندما يتوقف الآخر، أو بعد ١٠ ثوانٍ من انقطاعه.
The computer listens to something else now. Press the button to use this phone again.	يستمع الكمبيوتر إلى مصدر آخر الآن. اضغط الزر لاستخدام هذا الموبايل مرة أخرى.
This link has ended. Scan the QR code on the computer again.	انتهى هذا الرابط. امسح رمز QR على الكمبيوتر مرة أخرى.
The program on the computer was closed. When it is open again, scan its QR code.	أُغلق البرنامج على الكمبيوتر. عند فتحه مرة أخرى، امسح رمز QR فيه.
There was no connection for half an hour. Press the button to try again, or scan the QR code on the computer.	لم يكن هناك اتصال لنصف ساعة. اضغط الزر للمحاولة مرة أخرى، أو امسح رمز QR على الكمبيوتر.
This browser cannot use the microphone. Open the page in Safari or Chrome.	لا يستطيع هذا المتصفح استخدام الميكروفون. افتح الصفحة في Safari أو Chrome.
This phone has no microphone that a page can use.	لا يوجد في هذا الموبايل ميكروفون تستطيع الصفحة استخدامه.
The microphone did not start. Close other apps that use it, and press the button again.	لم يبدأ الميكروفون. أغلق التطبيقات الأخرى التي تستخدمه، ثم اضغط الزر مرة أخرى.
The microphone is not allowed: turn it on in the iPhone’s Settings, under Apps, for this browser, then press the button again.	الميكروفون غير مسموح به: فعّله لهذا المتصفح في إعدادات iPhone (التطبيقات)، ثم اضغط الزر مرة أخرى.
The microphone is not allowed: press the button beside the address, then Website Settings, set Microphone to Allow, and press the button here again.	الميكروفون غير مسموح به: اضغط الزر المجاور للعنوان، ثم إعدادات موقع الويب، واجعل الميكروفون «سماح»، ثم اضغط الزر هنا مرة أخرى.
The microphone is not allowed: press the icon before the address, then Permissions, allow Microphone, and press the button here again.	الميكروفون غير مسموح به: اضغط الرمز قبل العنوان، ثم الأذونات، واسمح بالميكروفون، ثم اضغط الزر هنا مرة أخرى.
The microphone is not allowed: allow it for this page beside the address, and press the button here again.	الميكروفون غير مسموح به: اسمح به لهذه الصفحة بجانب العنوان، ثم اضغط الزر هنا مرة أخرى.
The computer does not answer. Trying again… If it does not come back, scan the QR code again.	الكمبيوتر لا يستجيب، وتُعاد المحاولة… إن لم يعد الاتصال فامسح رمز QR مرة أخرى.
This kind of picture cannot be opened.	لا يمكن فتح هذا النوع من الصور.
No connection	لا يوجد اتصال
Only pictures can be added: PNG, JPG, GIF, WebP or BMP.	تُضاف الصور فقط: PNG أو JPG أو GIF أو WebP أو BMP.
That picture is too large (over 40 MB).	هذه الصورة كبيرة جدًا (أكثر من ٤٠ ميجابايت).
`;
  // (the model's name in a sentence: «نموذج سامح للكلام بالذكاء الاصطناعي», or «نموذج» and its English name)
  const mdl = a => (a === "Sameh's AI Speech Model" ? 'نموذج سامح للكلام بالذكاء الاصطناعي' : 'نموذج ' + a);
  // «٣ صور», «١١ صورة»
  const pics = n => n + (n % 100 >= 3 && n % 100 <= 10 ? ' صور' : ' صورة');
  // strings with a number or a name in them
  const RX = [
    [/^(\d+) verses, one at a time \(→\)$/, '$1 آيات، واحدة تلو الأخرى (←)'],
    [/^Show verse (\d+)$/, 'اعرض الآية $1'],
    [/^Not on screen: (.+)$/, 'ليست على الشاشة: $1'],
    [/^(.+) \(it did not play by itself: a picture is on the screen\)$/, (m, a) => t(a) + ' (لم تُشغَّل تلقائيًا: صورة معروضة على الشاشة)'],
    [/^Shift\+click another verse to show (.+) to it\.$/, 'انقر على آية أخرى مع Shift لعرض المقطع من $1 حتى تلك الآية.'],
    [/^Message: (.*)$/, 'رسالة: $1'],
    [/^Speech: (.+)$/, (m, a) => 'الكلام: ' + t(a)],
    [/^testing: (.+)$/, 'تجربة: $1'],
    [/^PC sound: (.+)$/, 'صوت الكمبيوتر: $1'],
    [/^From another PC on this network: (.+)$/, 'من كمبيوتر آخر على الشبكة نفسها: $1'],
    [/^([\d.]+) s before its words$/, '$1 ث قبل كلامها'],
    [/^([\d.]+) s after its words$/, '$1 ث بعد كلامها'],
    [/^Play its video: (.+)$/, 'شغّل الفيديو الخاص بها: $1'],
    [/^slide (\d+) of (\d+)$/, 'الشريحة $1 من $2'],
    [/^On screen: (.+)$/, 'على الشاشة: $1'],
    [/^Playing: (.+)$/, 'قيد التشغيل: $1'],
    [/^(\d+) on$/, 'مفعّل: $1'],
    [/^1 setting matches “(.+)”\.$/, 'إعداد واحد يطابق «$1».'],
    [/^(\d+) settings match “(.+)”\.$/, '$1 إعدادات تطابق «$2».'],
    [/^Nothing matches “(.+)”\. Try another word\.$/, 'لا يوجد ما يطابق «$1». جرّب كلمة أخرى.'],
    [/^“(.+)” is on the right\.$/, '«$1» في العمود الأيمن.'],
    [/^Could not cast: (.+)$/, 'تعذّر الإرسال إلى التلفزيون: $1'],
    [/^See all \((\d+)\)$/, 'عرض الكل ($1)'],
    [/^searched as «(.+)» \(YouTube had nothing for «(.+)»\)$/, 'بُحث عنها بـ«$1» (لم يجد يوتيوب شيئًا لـ«$2»)'],
    [/^searched as «(.+)»$/, 'بُحث عنها بـ«$1»'],
    // a hymn card's note: what was heard, the song it is, and what the video database has (app.js hymnNote)
    [/^Heard: “(.+?)”\. It is not in your playlists\.\s*(?:It is the song «(.+?)»\.\s*)?(.*)$/, (m, h, song, rest) =>
      `سُمعت: «${h}». ليست في قوائمك.` + (song ? ` إنها ترنيمة «${song}».` : '') + (rest ? ' ' + t(rest) : '')],
    [/^The video database has (\d+) by that name: press Play on the one you want\.$/, 'في قاعدة بيانات الفيديوهات $1 بهذا الاسم: اضغط «شغّل» على ما تريده.'],
    [/^Heard: “(.+)” \(not heard clearly enough to play by itself\)$/, 'سُمعت: «$1» (لم تُسمع بوضوح كافٍ لتُشغَّل تلقائيًا)'],
    [/^Heard: “(.+)” \(said, but not announced as a hymn we are about to sing, so it did not play by itself: press Play\)$/, 'سُمعت: «$1» (ذُكرت، لكن لم يُعلن عن ترنيمها، فلم تُشغَّل تلقائيًا: اضغط «شغّل»)'],
    [/^Heard: “(.+)”, the chorus$/, 'سُمعت: «$1»، القرار'],
    [/^Heard: “(.+)”$/, 'سُمعت: «$1»'],
    [/^Heard again: “(.+)”, the chorus$/, 'سُمعت مجددًا: «$1»، القرار'],
    [/^Heard again: “(.+)”$/, 'سُمعت مجددًا: «$1»'],
    [/^From slide (\d+)$/, 'من الشريحة $1'],
    [/^([\d.]+) s before$/, 'قبلها بـ $1 ث'],
    [/^([\d.]+) s after$/, 'بعدها بـ $1 ث'],
    // the phone's list of what was found: how it was found, and whether it went up (remote.html renderFound)
    [/^(Mentioned|Same chapter|Quoted|Next verse|Previous verse|Read on|Set prayer|Found)(, went up)?(, not sure)?$/, (m, how, up, unsure) => t(how) + (up ? '، وظهرت على الشاشة' : '') + (unsure ? '، غير مؤكد' : '')],
    [/^(Hymn announced|Hymn named|Asked for on the phone|Heard sung): «(.+)»$/, (m, how, heard) => t(how) + ': «' + heard + '»'],
    [/^(\d+) slides$/, '$1 شرائح'],
    [/^Video database: ([\d,]+) hymns from (\d+) lists?\. Searched when an announced hymn is not in your playlists, and by the box below\.$/, 'قاعدة بيانات الفيديوهات: $1 ترنيمة من $2 قائمة. يُبحث فيها عندما لا تكون الترنيمة المُعلن عنها في قوائمك، ومن المربع بالأسفل.'],
    [/^This (PC|Mac): (.+) → (.+)$/, (m, w, a, b) => (w === 'Mac' ? 'جهاز Mac هذا: ' : 'هذا الكمبيوتر: ') + t(a) + ' ← ' + t(b)],
    [/^Sameh's AI Speech Model is not for it: (.+)$/, (m, w) => 'لا يناسبه نموذج سامح للكلام بالذكاء الاصطناعي: ' + t(w)],
    [/^Sameh's AI Speech Model was too slow on it \(3 seconds of sound took ([\d.]+) s\)$/, 'كان نموذج سامح للكلام بالذكاء الاصطناعي بطيئًا عليه (استغرقت ٣ ثوانٍ من الصوت $1 ثانية)'],
    [/^(\d+) GB of memory \(6 GB needed\)$/, 'ذاكرة $1 جيجابايت فقط (يلزم ٦)'],
    [/^(.+): free, and no internet needed while listening\. Google listens until it is ready\.$/, (m, a) => mdl(a) + ' مجاني، ولا يحتاج إلى الإنترنت أثناء الاستماع. وإلى أن يكتمل تنزيله، يتولى Google الاستماع.'],
    [/^(.+) takes over when listening stops\.$/, (m, a) => 'سيتولى ' + mdl(a) + ' الاستماع بعد إيقاف الاستماع الحالي.'],
    [/^(.+) listens from now on\.$/, (m, a) => 'من الآن، يتولى ' + mdl(a) + ' الاستماع.'],
    [/^(.+) Google keeps listening\.$/, (m, e) => t(e) + ' ويواصل Google الاستماع.'],
    [/^The download stopped \(code (-?\d+)\)\. Try again carries on from where it stopped; the log has the details\.$/, 'توقف التنزيل (الرمز $1). «أعد المحاولة» يستكمل من حيث توقف، والتفاصيل في السجل.'],
    [/^([\d,]+) of ([\d,]+) MB$/, '$1 من $2 ميجابايت'],
    [/^\(3 seconds of sound took ([\d.]+) s\), so Automatic listens with Google\. Choosing On this (PC|Mac) uses it anyway\.$/, (m, n, w) => '(استغرقت ٣ ثوانٍ من الصوت ' + n + ' ثانية)، لذا يستمع «تلقائي» عبر Google. واختيار «' + (w === 'Mac' ? 'على جهاز Mac هذا' : 'على هذا الكمبيوتر') + '» يستخدمه رغم ذلك.'],
    [/^This (PC|Mac) turned out too slow for the speech model \(3 seconds of sound took ([\d.]+) s\), so Google listens\. Settings → Speech recognition → On this PC uses it anyway\.$/, (m, w, n) => 'تبيّن أن ' + (w === 'Mac' ? 'جهاز Mac هذا' : 'هذا الكمبيوتر') + ' بطيء على نموذج الكلام (استغرقت ٣ ثوانٍ من الصوت ' + n + ' ثانية)، لذا يتولى Google الاستماع. الإعدادات ← التعرّف على الكلام ← «على هذا الكمبيوتر» يستخدمه رغم ذلك.'],
    [/^Windows default microphone \((.+)\)$/, 'ميكروفون Windows الافتراضي ($1)'],
    [/^Everything this PC plays \((.+)\)$/, 'كل ما يشغّله هذا الكمبيوتر ($1)'],
    [/^(\d+) translations: (\d+) on this PC, the ESV, (\d+) from API\.Bible \(list of (.+)\)\.$/, '$1 ترجمة: $2 على هذا الكمبيوتر، وESV، و$3 من API.Bible (قائمة $4).'],
    [/^([\d.]+) s before the end$/, '$1 ث قبل النهاية'],
    [/^Version (.+) is ready\. It goes in the next time the app opens\.$/, 'النسخة $1 جاهزة، وستُثبَّت عند فتح البرنامج في المرة القادمة.'],
    [/^Version (.+) is out\. It downloads when listening stops\.$/, 'صدرت النسخة $1، وستُنزَّل عند توقف الاستماع.'],
    [/^Version (.+) is out \((.+)\)\. Download it from GitHub\.$/, (m, v, w) => `صدرت النسخة ${v} (${t(w)}). نزّلها من GitHub.`],
    [/^Version (.+) is out\. Download it from GitHub\.$/, 'صدرت النسخة $1. نزّلها من GitHub.'],
    [/^Version (.+) is out \((.+)\)\.$/, (m, v, w) => `صدرت النسخة ${v} (${t(w)}).`],
    [/^Version (.+) is out\.$/, 'صدرت النسخة $1.'],
    [/^Downloading version (.+?)…(?: (\d+)%)?$/, (m, v, n) => `جارٍ تنزيل النسخة ${v}…${n ? ` ${n}%` : ''}`],
    [/^Checking version (.+)…$/, 'جارٍ التحقق من النسخة $1…'],
    [/^Updating to (.+)…$/, 'جارٍ التحديث إلى $1…'],
    [/^Updated to (.+) \(it was (.+)\)\.$/, 'تم التحديث إلى $1 (كانت $2).'],
    [/^Could not update: (.+)$/, 'تعذّر التحديث: $1'],
    [/^Version (.+)$/, 'النسخة $1'],
    [/^Verse: (.+)$/, 'الآية: $1'],
    [/^It could not start: (.+)$/, 'تعذّر البدء: $1'],
    [/^Listening to: (.+), in (.+)\. Click to change\.$/, (m, a, b) => `يستمع إلى: ${t(a)}، ${t(b)}. انقر للتغيير.`],
    [/^The input stopped \((.+)\)\. Reconnecting…$/, (m, a) => `توقف الصوت الوارد (${t(a)}). جارٍ إعادة الاتصال…`],
    [/^Not translated: (.+)$/, (m, a) => 'لم تُترجم: ' + t(a)],
    [/^Translation paused: (.+)$/, (m, a) => 'الترجمة متوقفة مؤقتًا: ' + t(a)],
    [/^Google Translate asked us to wait \(too many requests\)\.\s*(.*)$/, (m, a) => 'طلبت خدمة Google Translate الانتظار (طلبات كثيرة).' + (a ? ' ' + t(a) : '')],
    [/^It tries again by itself at (.+)\.$/, 'ستُعاد المحاولة تلقائيًا الساعة $1.'],
    [/^Lost touch with Arabic Church Assistant: (.+)$/, 'انقطع الاتصال بالبرنامج: $1'],
    [/^Microphone not allowed: (.+)$/, 'الميكروفون غير مسموح به: $1'],
    [/^Could not send: (.+)$/, 'تعذّر الإرسال: $1'],
    [/^The microphone needs the secure address: (.+)$/, 'يحتاج الميكروفون إلى العنوان الآمن: $1'],
    // 8 Dec 2026: the search's slide, the next-up preview, the History tab's once-each list
    [/^Slide (\d+) of (\d+)$/, 'الشريحة $1 من $2'],
    [/^PowerPoint · slide (\d+)$/, 'باوربوينت · الشريحة $1'],
    // (under a song on the screen: lyWhereText)
    [/^Slide (\d+) of (\d+)\. ← → move between slides(\.|; the slide being sung is followed when it is heard\.)$/, (m, a, b, end) =>
      `الشريحة ${a} من ${b}. استخدم ← → للتنقل بين الشرائح` + (end === '.' ? '.' : '، وتُتابَع الشريحة التي تُرنَّم تلقائيًا عند سماعها.')],
    [/^The chorus, slide (\d+) of (\d+)$/, 'القرار، الشريحة $1 من $2'],
    [/^Heard in slide (\d+)$/, 'سُمعت في الشريحة $1'],
    [/^Next in the plan \(N\): (.+)$/, (m, x) => 'التالي في الترتيب (N): ' + x],
    [/^Went on the screen \((\d+)\)$/, 'ما عُرض على الشاشة ($1)'],
    [/^In the order it went up \((\d+)\)$/, 'بترتيب عرضها ($1)'],
    [/^slides (\d+) to (\d+)$/, 'الشرائح من $1 إلى $2'],
    [/^slide (\d+)$/, 'الشريحة $1'],
    [/^(\d+) times$/, (m, n) => (n === '2' ? 'مرتين' : +n <= 10 ? n + ' مرات' : n + ' مرة')],
    [/^Transcript \((\d+) sentences?\)$/, 'ما قيل ($1 جملة)'],
    [/^(\d+) shown$/, 'عُرض $1'],
    [/^Sending (\d+) of (\d+)…$/, 'جارٍ إرسال $1 من $2…'],
    [/^Not sent: (.+)$/, 'لم تُرسَل: $1'],
    [/^Getting (\d+) of (\d+)…$/, 'جارٍ تنزيل $1 من $2…'],
    [/^Download the other (\d+)$/, 'تنزيل الباقي ($1)'],
    [/^Save (\d+) to Photos$/, 'حفظ $1 في الصور'],
    [/^Then choose “Save \d+ Images”\.$/, 'ثم اختر «حفظ الصور».'],
    [/^(\d+) photos saved$/, (m, n) => n === '2' ? 'حُفظت صورتان' : 'حُفظت ' + pics(n)],
    [/^(\d+) of (\d+)$/, '$1 من $2'],
    [/^(\d+) pictures added$/, (m, n) => n === '2' ? 'أُضيفت صورتان' : 'أُضيفت ' + pics(n)],
    [/^(\d+) added, (\d+) not sent$/, 'أُضيف $1، ولم يُرسَل $2'],
    [/^(\d+) not sent$/, (m, n) => n === '2' ? 'لم تُرسَل صورتان' : 'لم تُرسَل ' + pics(n)],
    [/^(\d+) screens, extended$/, (m, n) => (n === '2' ? 'شاشتان، بالتوسيع' : n + ' شاشات، بالتوسيع')],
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
