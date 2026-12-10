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
Start or stop listening (L)	شغّل أو وقّف الاستماع (L)
Sound level: it moves when someone speaks	مستوى الصوت: بيتحرك لما حد يتكلم
What it listens to	بيسمع إيه
Language	اللغة
What goes on screen without a click	اللي بيطلع على الشاشة من غير ما تدوس
How early the next slide goes up	الشريحة اللي بعدها تطلع بدري قد إيه
Hold (H): nothing goes on screen by itself	انتظار (H): مفيش حاجة تطلع على الشاشة لوحدها
Search songs, the Bible and YouTube	دوّر في الترانيم والكتاب المقدس ويوتيوب
Ctrl+K or / from anywhere	Ctrl+K أو / من أي مكان
Search results	نتائج البحث
Open the display on the projector	افتح العرض على الداتا شو
Settings	الإعدادات
Where in the recording	إحنا فين في التسجيل
Drag to jump in the recording	اسحب عشان تروح لمكان تاني في التسجيل
Views	الأقسام
Transcript	اللي بيتقال
The speech engine	محرك الكلام
اكتب جملة تجرّب بيها · type a sentence to test	اكتب جملة تجرّب بيها
Type a sentence to test	اكتب جملة تجرّب بيها
Detected	اللي لقاه
Find a verse: يوحنا ٣ ١٦ · John 3:16 · or its words	دوّر على آية: يوحنا ٣ ١٦ · أو كلامها
Find a verse	دوّر على آية
Bible	الكتاب المقدس
Find a book… سفر · John	دوّر على سفر…
Find a book	دوّر على سفر
Find a song	دوّر على ترنيمة
Add a newer copy of the song database	ضيف نسخة أحدث من قاعدة الترانيم
A song's name or words: اشتياق	اسم الترنيمة أو كلامها: اشتياق
Search the songs	دوّر في الترانيم
The song	الترنيمة
Find it on YouTube by its name and «كلمه ولحن»	دوّر عليها في يوتيوب باسمها و«كلمه ولحن»
Videos	الفيديوهات
Where to look	تدوّر فين
Notice when a title from our playlists is said	انتبه لما يتقال اسم من قوائمنا
Paste a YouTube playlist, video or channel link	الصق لينك قائمة أو فيديو أو قناة من يوتيوب
A YouTube link	لينك يوتيوب
Its titles are listened for, and a hymn plays when it is announced	البرنامج بيسمع أساميها، والترنيمة بتشتغل لما تتعلن
Searched when a hymn is not in our playlists. Never plays by itself.	بندوّر فيها لما الترنيمة متكونش في قوائمنا. مبتشتغلش لوحدها أبداً.
Search YouTube: a hymn's name, ترنيمة…	دوّر في يوتيوب: اسم ترنيمة…
Search	دوّر
Images	الصور
What to show	هتعرض إيه
How much of the picture	قد إيه من الصورة
Drag to choose the part that goes on screen	اسحب عشان تختار الجزء اللي يطلع على الشاشة
Zoom out	صغّر
Zoom	تكبير
Zoom in	كبّر
Save the part in the frame as a new picture	احفظ الجزء اللي في الإطار كصورة جديدة
Plan	الترتيب
One per line: يوحنا ٣: ١٦ · رومية ٨: ٢٨-٣٠ · John 14:6 · or a hymn title	واحد في كل سطر: يوحنا ٣: ١٦ · رومية ٨: ٢٨-٣٠ · أو اسم ترنيمة
History	السجل
Which service	أنهي خدمة
Save this service's verses and transcript as a text file	احفظ آيات الخدمة دي واللي اتقال فيها في ملف نص
Open the folder with all the services	افتح الفولدر اللي فيه كل الخدمات
On screen	على الشاشة
Display preview	معاينة العرض
Video position	مكان الفيديو
Drag to go to another part of the video	اسحب عشان تروح لجزء تاني في الفيديو
Back 10 seconds	ارجع ١٠ ثواني
Forward 10 seconds	قدّم ١٠ ثواني
Mute / unmute the video	اكتم / شغّل صوت الفيديو
Volume	الصوت
Video volume	صوت الفيديو
The slide before (←)	الشريحة اللي قبلها (←)
The next slide (→)	الشريحة اللي بعدها (→)
All the slides of this song	كل شرائح الترنيمة دي
Zoom out (−)	صغّر (−)
Zoom in (+)	كبّر (+)
The whole picture (0)	الصورة كلها (0)
Previous verse (←)	الآية اللي قبلها (←)
Next verse (→)	الآية اللي بعدها (→)
Back to what was on screen before (Backspace)	ارجع للي كان على الشاشة قبل كده (Backspace)
Clear the screen (Esc)	امسح الشاشة (Esc)
Title (optional): إعلانات · Announcements	العنوان (اختياري): إعلانات
Title	العنوان
The message: a sermon title, prayer points, an announcement…	الرسالة: عنوان عظة، طلبات صلاة، إعلان…
Message	الرسالة
Layout	الشكل
Background	الخلفية
The link	اللينك
Click to select, then copy	دوس عشان تحدده، وبعدين انسخه
Dismiss	اقفل
Its words on the screen, a slide at a time	كلامها على الشاشة، شريحة شريحة
Look for it on YouTube, with «كلمه ولحن» (Videos)	دوّر عليها في يوتيوب مع «كلمه ولحن» (الفيديوهات)
Never put this verse up by itself when it is quoted	متعرضش الآية دي لوحدها لما حد يقتبسها
Add to the service plan	ضيفها لترتيب الخدمة
Start listening	ابدأ الاستماع
Stop listening	وقّف الاستماع
AR+EN	ع+EN
Listen to	يسمع من
Microphone	المايك
Arabic + English	عربي + إنجليزي
The pastor's microphone, this PC's own sound, or a recording to test with	مايك اللي بيتكلم، أو صوت الكمبيوتر ده، أو تسجيل تجرّب بيه
Arabic	عربي
English	إنجليزي
Speech recognition:	التعرف على الكلام:
change in Settings	غيّره من الإعدادات
Automatic	تلقائي
References	الشواهد
A verse named aloud, «يوحنا ٣: ١٦», goes up	لما حد يقول شاهد زي «يوحنا ٣: ١٦»، الآية تطلع
Clear quotes	الاقتباسات الواضحة
A clear quote of a verse goes up	لما حد يقتبس آية بوضوح، تطلع
Look for quotes	دوّر على الاقتباسات
Quoted verses are found and listed	بيلاقي الآيات اللي بتتقتبس ويحطها في القائمة
Follow the reading	تابع القراءة
The next verse goes up as it is read	الآية اللي بعدها تطلع وهي بتتقري
Follow the song	تابع الترنيمة
The slide being sung goes up	الشريحة اللي بتترنم تطلع
Next slide	الشريحة اللي بعدها
Announced hymns	الترانيم اللي بتتعلن
A hymn from our playlists plays when it is announced	ترنيمة من قوائمنا تشتغل لما تتعلن
Hold stops all of these until it is turned off.	الانتظار بيوقف كل ده لحد ما تقفله.
Hold	انتظار
move	تنقّل
show or play	اعرض أو شغّل
close	اقفل
A reference like «يوحنا ٣ ١٦» or «John 3:16» goes straight to the verse	شاهد زي «يوحنا ٣ ١٦» أو «John 3:16» يوديك على الآية على طول
Projector	الداتا شو
Pause	إيقاف مؤقت
Stop test	وقّف التجربة
Live	مباشر
Lyrics	الكلمات
Made by	عمله
Loading…	بيحمّل…
Clear	امسح
Press	دوس
. What is said shows here.	. اللي بيتقال هيظهر هنا.
To test: the microphone menu →	عشان تجرّب: قائمة المايك ←
Test with a recording or video…	جرّب بتسجيل أو فيديو…
, or type a sentence below.	، أو اكتب جملة تحت.
Send	ابعت
Verses and hymns show up here as they are said.	الآيات والترانيم بتظهر هنا أول ما تتقال. زرار
puts one on screen.	بيطلّعها على الشاشة.
Show	اعرض
or	أو
Play	شغّل
Went on screen by itself	طلعت على الشاشة لوحدها
Not on screen	مش على الشاشة
Song database…	قاعدة الترانيم…
Add the song database:	ضيف قاعدة الترانيم:
, or a newer	، أو ملف أحدث:
file.	.
Choose the song database…	اختار قاعدة الترانيم…
No song chosen	لسه مختارتش ترنيمة
YouTube: كلمه ولحن	يوتيوب: كلمه ولحن
Show from the start	اعرض من الأول
Choose a song on the left, then click a slide to show it.	اختار ترنيمة من الشمال، وبعدين دوس على شريحة عشان تعرضها.
move between slides.	عشان تتنقل بين الشرائح.
YouTube	يوتيوب
Our playlists	قوائمنا
Video database	قاعدة الفيديوهات
Listen for our playlists' titles	خد بالك من أسامي قوائمنا
Playlists and channels	القوائم والقنوات
Add to our playlists	ضيفها لقوائمنا
Add to the video database	ضيفها لقاعدة الفيديوهات
Just mentioned	اتذكرت دلوقتي
Upload	ارفع
Drop pictures here, paste one (	اسحب الصور وسيبها هنا، أو الصق صورة (
), or	)، أو
choose files	اختار ملفات
PNG, JPG, GIF or WebP. Kept on this PC.	صور PNG أو JPG أو GIF أو WebP. بتتحفظ على الكمبيوتر ده.
No picture chosen	لسه مختارتش صورة
Whole picture	الصورة كلها
Part of it	جزء منها
Press a picture to show it. Zoom and drag to show a part;	دوس على صورة عشان تعرضها. كبّر واسحب عشان تعرض جزء منها؛
Crop	قص
saves that part.	بيحفظ الجزء ده.
Show on screen	اعرض على الشاشة
List the service's verses and hymns. Click one to show it;	اكتب آيات الخدمة وترانيمها. دوس على واحدة عشان تعرضها؛
Next in plan	اللي بعده في الترتيب
) goes down the list.	) بينزل في القائمة.
Add to plan	ضيف للترتيب
Clear the plan	امسح الترتيب
Save as text…	احفظه كنص…
Open folder	افتح الفولدر
Nothing showing	مفيش حاجة معروضة
Restart	من الأول
Mute	اكتم
Unmute	شغّل الصوت
Stop video	وقّف الفيديو
Previous slide	الشريحة اللي قبلها
See all the slides	شوف كل الشرائح
Zoom −	صغّر −
Zoom +	كبّر +
Whole	كلها
The arrow keys move the zoomed part while the picture is up.	الأسهم بتحرّك الجزء المكبّر والصورة معروضة.
Prev	السابق
Next	التالي
Back	رجوع
Put a message on screen	اعرض رسالة على الشاشة
Display links: OBS, another PC	لينكات العرض: OBS، كمبيوتر تاني
The look comes from	الشكل بييجي من
. A link made here changes it for one screen only, like a lower third in OBS.	. اللينك اللي تعمله هنا بيغيّره لشاشة واحدة بس، زي الثلث السفلي في OBS.
Layout: from Settings	الشكل: من الإعدادات
Full screen	ملء الشاشة
Lower third	الثلث السفلي
Background: from Settings	الخلفية: من الإعدادات
Dark	غامق
Black	أسود
Light	فاتح
Transparent	شفاف
Green screen	شاشة خضرا
show newest	اعرض الأحدث
verse	آية
back	رجوع
clear	امسح
hold	انتظار
listen	استماع
next in plan	اللي بعده في الترتيب
search	دوّر
Song heard	ترنيمة اتسمعت
Looking for its video…	بيدوّر على الفيديو بتاعها…
Other videos	فيديوهات تانية
Open in Lyrics	افتح في الكلمات
Hymn announced	ترنيمة اتعلنت
Search YouTube for it	دوّر عليها في يوتيوب
Hymn	ترنيمة
Song	ترنيمة
Picture	صورة
Open on YouTube	افتح في يوتيوب
Card only	كارت بس
Mentioned	اتذكرت
Same chapter	نفس الأصحاح
Quoted	اقتباس
Next verse	الآية اللي بعدها
Previous verse	الآية اللي قبلها
Read on	كمّل القراءة
Set prayer	صلاة محفوظة
not sure	مش أكيد
in the plan	في الترتيب
Not sure of the place	مش متأكد من المكان
Click a verse to show it. Shift+click a second verse for a passage.	دوس على آية عشان تعرضها. دوس Shift مع آية تانية عشان تعرض فقرة.
Getting the songs ready: a few seconds…	بيجهّز الترانيم: ثواني…
Show it again	اعرضها تاني
Show it again, whole	اعرضها كلها تاني
Open it in Lyrics	افتحها في الكلمات
Show the words	اعرض الكلمات
Play it on screen	شغّلها على الشاشة
Play this video on screen	شغّل الفيديو ده على الشاشة
On screen, zoomed in	على الشاشة، متكبّرة
Just cropped	اتقصّت دلوقتي
All of it shows	باينة كلها
This part shows	الجزء ده اللي باين
the chorus	القرار
Take this list out of the video database	شيل القائمة دي من قاعدة الفيديوهات
The video database has it	موجودة في قاعدة الفيديوهات
Remove this playlist	امسح القائمة دي
+ Our playlists	+ قوائمنا
by itself: its title was said	لوحدها: اسمها اتقال
by itself: reference heard	لوحدها: الشاهد اتسمع
by itself: verse number heard	لوحدها: رقم الآية اتسمع
by itself: quote heard	لوحدها: الاقتباس اتسمع
by itself: quote heard (with the verses before it)	لوحدها: الاقتباس اتسمع (مع الآيات اللي قبله)
by itself: set prayer	لوحدها: صلاة محفوظة
by itself: “next verse” said	لوحدها: حد قال «الآية اللي بعدها»
by itself: “previous verse” said	لوحدها: حد قال «الآية اللي قبلها»
by itself: followed the reading	لوحدها: ماشية مع القراءة
by itself: followed the reading (verse ended)	لوحدها: ماشية مع القراءة (الآية خلصت)
by itself: the reading stopped, back one verse	لوحدها: القراءة وقفت، رجعت آية
by itself: chapter announced, opening words heard	لوحدها: الأصحاح اتعلن وأول كلامه اتسمع
operator: a card	من الكمبيوتر: كارت
operator: Bible tab	من الكمبيوتر: الكتاب المقدس
operator: search	من الكمبيوتر: البحث
operator: plan	من الكمبيوتر: الترتيب
phone remote	ريموت الموبايل
operator: next / previous	من الكمبيوتر: اللي بعده / اللي قبله
operator: Enter	من الكمبيوتر: Enter
operator: transcript	من الكمبيوتر: اللي بيتقال
operator: history	من الكمبيوتر: السجل
operator	من الكمبيوتر
the video ended	الفيديو خلص
— screen cleared	— الشاشة اتمسحت
graphics card	كارت الشاشة
processor	المعالج
online	أونلاين
listening	بيسمع
not installed	مش متسطّب
stopped	واقف
starting…	بيبدأ…
connecting…	بيتصل…
loading the model…	بيحمّل النموذج…
ready	جاهز
problem	مشكلة
no speech model	مفيش نموذج كلام
recording	بيسجّل
Van Dyke (with tashkeel)	فاندايك (بالتشكيل)
Van Dyke	فاندايك
preparing quote search…	بيجهّز البحث في الاقتباسات…
preparing English quotes…	بيجهّز الاقتباسات الإنجليزي…
an online service	خدمة أونلاين
the model on this PC (graphics card)	النموذج على الكمبيوتر ده (كارت الشاشة)
the model on this PC (processor)	النموذج على الكمبيوتر ده (المعالج)
Bible not loaded	الكتاب المقدس متحمّلش
Loading the Bible…	بيحمّل الكتاب المقدس…
Hold is on.	الانتظار شغّال.
Verses are still found and listed, but nothing goes on screen by itself.	لسه بيلاقي الآيات ويحطها في القائمة، بس مفيش حاجة بتطلع على الشاشة لوحدها.
Turn Hold off	اقفل الانتظار
Display opened. Double-click it (or press F11) for full screen.	العرض اتفتح. دوس عليه مرتين (أو F11) عشان يملا الشاشة.
Nothing to go back to.	مفيش حاجة نرجع لها.
Finished the recording.	التسجيل خلص.
The display window was blocked. Click	نافذة العرض اتمنعت. دوس
Open display	افتح العرض
again.	تاني.
Search settings	دوّر في الإعدادات
Hugging Face token	توكن Hugging Face
API key	مفتاح API
Search: NIV, King James, New Living…	دوّر: NIV، King James، New Living…
Search the translations	دوّر في الترجمات
English translations	الترجمات الإنجليزية
ESV API key	مفتاح ESV
API.Bible key	مفتاح API.Bible
Paste a YouTube playlist (or single video) link	الصق لينك قائمة يوتيوب (أو فيديو واحد)
QR code for the phone remote	كود QR لريموت الموبايل
A new address: the old link stops working	عنوان جديد: اللينك القديم هيبطل يشتغل
What happened, or what would help?	إيه اللي حصل، أو إيه اللي ممكن يساعد؟
Your email, for an answer	إيميلك، عشان نرد عليك
Changes save by themselves	التغييرات بتتحفظ لوحدها
← Back to the console	ارجع للبرنامج
Fold all	اقفل الكل
Menus and help	القوائم والشرح
Listening	الاستماع
Speech engine	محرك الكلام
Restart it	شغّله من جديد
Show its log	اعرض السجل
Speech recognition	التعرف على الكلام
Free · online · needs Google Chrome	مجاني · أونلاين · محتاج Google Chrome
On this PC	على الكمبيوتر ده
Free · offline · needs an NVIDIA card (6 GB), Intel Arc or a fast processor · 7 GB download	مجاني · من غير نت · محتاج كارت NVIDIA (6 جيجا) أو Intel Arc أو معالج سريع · تحميل 7 جيجا
This PC's model when it is installed and the graphics are good enough, otherwise Google	نموذج الكمبيوتر ده لو متسطّب وكارت الشاشة كويس كفاية، غير كده Google
Paid, about $0.12 an hour · online · Arabic and English, also mixed	بفلوس، حوالي ١٢ سنت في الساعة · أونلاين · عربي وإنجليزي، وكمان مخلوطين
The model is free, but Hugging Face asks for a sign-in: 1. make an account at	النموذج مجاني، بس Hugging Face عايز تسجيل دخول: ١. اعمل حساب على
; 2. accept the terms on	؛ ٢. وافق على الشروط في
the model's page	صفحة النموذج
; 3. make a	؛ ٣. اعمل توكن
token at	على
and paste it here.	والصقه هنا.
Save and download	احفظ ونزّل
Download it now	نزّله دلوقتي
Stop the download	وقّف التحميل
✓ Key saved on this PC	✓ المفتاح محفوظ على الكمبيوتر ده
Change key	غيّر المفتاح
Save key	احفظ المفتاح
Tell it the Bible book names and hymn titles	عرّفه أسامي الأسفار وأسامي الترانيم
About a third of a cent each time listening starts.	حوالي تلت سنت كل مرة الاستماع يبدأ.
Google and Soniox need internet. If they stop answering, the model on this PC takes over when it is installed.	Google وSoniox محتاجين نت. لو بطّلوا يردّوا، نموذج الكمبيوتر ده بيكمّل مكانهم لو متسطّب.
Speak and watch its bar move	اتكلم وشوف الشريط بيتحرك
MICROPHONES	المايكات
THIS PC'S SOUND — a video, Zoom, a stream	صوت الكمبيوتر ده — فيديو، Zoom، بث
Best: a feed from the sound desk. To test with a recording: the console's microphone menu →	الأحسن: خط من مكسر الصوت. عشان تجرّب بتسجيل: قائمة المايك في البرنامج ←
Arabic only	عربي بس
English only	إنجليزي بس
Arabic + English catches English quotes without switching.	عربي + إنجليزي بيلقط الاقتباسات الإنجليزي من غير ما تغيّر.
End of a sentence	آخر الجملة
The pause that ends it	السكتة اللي بتنهيها
Shorter: verses appear sooner. Longer: fewer sentences cut by a breath.	أقصر: الآيات تطلع أسرع. أطول: جمل أقل بتتقطع بنَفَس.
Voice sensitivity	حساسية الصوت
Higher if quiet speech is missed; lower if music is taken for speech.	علّيها لو الكلام الواطي بيضيع؛ وطّيها لو الموسيقى بتتحسب كلام.
Microphone volume	صوت المايك
Make a quiet microphone louder	علّي صوت المايك الواطي
For listening and for the recording.	للاستماع وللتسجيل.
Run the speech model on	شغّل نموذج الكلام على
Graphics card	كارت الشاشة
Processor	المعالج
Automatic: the graphics card when it can, else the processor. Changing it restarts the engine.	تلقائي: كارت الشاشة لو ينفع، غير كده المعالج. لو غيّرته المحرك هيشتغل من جديد.
Records	السجلات
Kept on this PC	محفوظة على الكمبيوتر ده
Each service's history (what was heard and shown) and the logs (60 days) are always kept.	سجل كل خدمة (اللي اتسمع واللي اتعرض) وملفات السجل (٦٠ يوم) بيتحفظوا على طول.
History folder	فولدر السجل
Log folder	فولدر ملفات السجل
Recordings folder	فولدر التسجيلات
Record what is listened to	سجّل اللي بيتسمع
About 11 MB an hour, kept	حوالي 11 ميجا في الساعة، بيتحفظ
weeks.	أسابيع.
Send statistics to help app development	ابعت إحصائيات تساعد في تطوير البرنامج
English on screen	الإنجليزي على الشاشة
Under the Arabic	تحت العربي
Getting the list…	بيجيب القائمة…
Free for churches: make an account at	مجاني للكنائس: اعمل حساب على
→ paste the key here.	← الصق المفتاح هنا.
✓ ESV key saved on this PC	✓ مفتاح ESV محفوظ على الكمبيوتر ده
Test	جرّب
Cancel	إلغاء
NIV, NKJV and others come from	ترجمات NIV وNKJV وغيرها بتيجي من
: its free plan gives up to 3 of them.	: الباقة المجانية بتديك لحد ٣ منها.
Add them to your API.Bible app and paste its key here.	ضيفها للتطبيق بتاعك في API.Bible والصق المفتاح بتاعه هنا.
✓ API.Bible key saved on this PC	✓ مفتاح API.Bible محفوظ على الكمبيوتر ده
English quotes are found in any translation. Its initials show after each verse.	الاقتباسات الإنجليزي بتتلقى في أي ترجمة. اختصارها بيظهر بعد كل آية.
English quotes	الاقتباسات الإنجليزي
Show the Arabic verse with the English under it	اعرض الآية بالعربي والإنجليزي تحتها
Detection	الاكتشاف
Auto-show	اعرض لوحده
References said go up by themselves	الشواهد اللي بتتقال بتطلع لوحدها
On	شغّال
Show the next verse when it is read	اعرض الآية اللي بعدها لما تتقري
In a reading, move on as each verse ends	في القراءة، انقل مع آخر كل آية
In an announced passage, or after 3 verses in a row. It stops at the end of a chapter.	في فقرة اتعلنت، أو بعد ٣ آيات ورا بعض. بيقف في آخر الأصحاح.
How early: 0 waits for the last word; 1 s is about two words before it.	بدري قد إيه: 0 يستنى آخر كلمة؛ 1 ث حوالي كلمتين قبلها.
Follow “next verse”	تابع «الآية اللي بعدها»
«العدد اللي بعده» · “next verse”	«العدد اللي بعده»
Move to the next or previous verse when it is said	انقل للآية اللي بعدها أو اللي قبلها لما حد يقولها
A bare «اللي بعده» counts only during a reading.	«اللي بعده» لوحدها بتتحسب بس وقت القراءة.
A song's words from the song list	كلام ترنيمة من قائمة الترانيم
Show the slide being sung	اعرض الشريحة اللي بتترنم
While a song's words are on the screen. Off by default: the slides move with ← → or a click.	وكلام الترنيمة على الشاشة. مقفول في الأول: الشرائح بتتحرك بـ ← → أو بدوسة.
When the next slide goes up. It keeps time with the music, even when the words are not heard.	إمتى الشريحة اللي بعدها تطلع. بيمشي مع إيقاع الموسيقى، حتى لو الكلام مش مسموع.
Catch quotes	التقط الاقتباسات
Verses quoted without a reference	آيات بتتقتبس من غير شاهد
Auto-show quotes	اعرض الاقتباسات لوحدها
Put them on screen by themselves	طلّعها على الشاشة لوحدها
Only clear quotes, about 6 words of the verse in a row. Off by default: a few words can point to the wrong verse.	الاقتباسات الواضحة بس، حوالي ٦ كلمات من الآية ورا بعض. مقفول في الأول: كلمات قليلة ممكن توديك لآية غلط.
Show a quote while it is still being said	اعرض الاقتباس وهو لسه بيتقال
Set prayers	الصلوات المحفوظة
Said every service	بتتقال كل خدمة
Not quotes: «باسم الآب والابن والروح القدس» should not bring up Matthew 28:19. Each is known by its first five words.	مش اقتباسات: «باسم الآب والابن والروح القدس» مينفعش تطلّع متى ٢٨: ١٩. كل واحدة بتتعرف من أول خمس كلمات.
＋ Add one	＋ ضيف واحدة
Save	احفظ
Back to the built-in list	ارجع للقائمة الأصلية
Ignore	تجاهل
: not a quote.	: مش اقتباس.
: a card, never on screen by itself.	: كارت، عمره ما يطلع على الشاشة لوحده.
Show passage	اعرض الفقرة
: goes up like a clear quote.	: بتطلع زي الاقتباس الواضح.
YouTube videos	فيديوهات يوتيوب
Playlists	القوائم
Saved on this PC	محفوظة على الكمبيوتر ده
Add	ضيف
When a title is said («هنرنم ترنيمة …»), its video is ready in the console.	لما يتقال اسم («هنرنم ترنيمة …»)، الفيديو بتاعها بيبقى جاهز في البرنامج.
Detect titles	التقط الأسامي
Play automatically	شغّل لوحده
Play a hymn on the display when it is announced	شغّل الترنيمة على العرض لما تتعلن
Only when singing is announced («خلونا نرنم …», “let's sing …”). Otherwise its card has a Play button.	بس لما يتعلن إننا هنرنم («خلونا نرنم …»). غير كده الكارت بتاعها فيه زرار تشغيل.
Play each hymn by itself only once	شغّل كل ترنيمة لوحدها مرة واحدة بس
Display	العرض
Arabic font	الخط العربي
Tashkeel	التشكيل
Show tashkeel	اعرض التشكيل
English underneath	الإنجليزي تحت
Text size	حجم الخط
Line spacing	المسافة بين السطور
Between verses	بين الآيات
Fade + rise	يبهت ويطلع لفوق
Fade	يبهت
Slide up	يتزحلق لفوق
Slide sideways	يتزحلق للجنب
Instant (no animation)	على طول (من غير حركة)
Speed	السرعة
▶ Try it in the preview	▶ جرّبه في المعاينة
Display screen	شاشة العرض
Show the display on	افتح العرض على
Automatic: the second screen (projector)	تلقائي: الشاشة التانية (الداتا شو)
With one screen it opens as a window. Double-click it for full screen.	لو في شاشة واحدة بيفتح في نافذة. دوس عليه مرتين عشان يملا الشاشة.
Open the display	افتح العرض
When the app starts	لما البرنامج يفتح
Reference after the verse	الشاهد بعد الآية
Show it	اعرضه
About	عن البرنامج
. Free to share with other churches:	. مجاني، وتقدر تديه لكنائس تانية:
Updates	التحديثات
Update by itself when a new version is out	يحدّث نفسه لما تنزل نسخة جديدة
Check now	شوف دلوقتي
Restart now	شغّله من جديد دلوقتي
Update now	حدّث دلوقتي
for Mac	للـMac
move the app into Applications, then open it from there	انقل البرنامج لفولدر Applications وبعدين افتحه من هناك
this Mac user can't change the app	المستخدم ده على الـMac ميقدرش يغيّر البرنامج
this copy of the app is not signed	النسخة دي من البرنامج مش موقّعة
there is no zip for this Mac in it	مفيهاش ملف للـMac ده
it has no update package	مفيهاش حزمة تحديث
this is not the app as it is released	دي مش نسخة البرنامج زي ما نزلت
this folder is a git checkout: updated with git	الفولدر ده نسخة git: بيتحدّث بـ git
the app's folder can't be written to	مينفعش نكتب في فولدر البرنامج
updates go in by themselves in the desktop app	التحديثات بتتسطّب لوحدها في برنامج الكمبيوتر
Open the download page	افتح صفحة التحميل
Preview	المعاينة
Saved. Every display changes as you go.	اتحفظ. كل العروض بتتغير على طول.
Phone remote	ريموت الموبايل
On a phone on the same Wi-Fi, open	من موبايل على نفس الواي فاي، افتح
and enter the PIN	واكتب الرقم السري
The first time, the phone warns about the address: choose	أول مرة، الموبايل هيحذّرك من العنوان: اختار
From any network	من أي شبكة
For a phone on mobile data or another Wi-Fi. The link changes each time; no PIN needed.	لموبايل على باقة النت أو واي فاي تاني. اللينك بيتغير كل مرة؛ ومن غير رقم سري.
Scan it with the phone's camera.	امسحه بكاميرا الموبايل.
Copy link	انسخ اللينك
New link	لينك جديد
Ideas and problems	أفكار ومشاكل
Something not working, or an idea that would help?	في حاجة مش شغالة، ولا عندك فكرة تفيد؟
Write to the developer	ابعت للمطوّر
A problem	مشكلة
An idea	فكرة
The app's version and this PC's name go with it.	نسخة البرنامج واسم الكمبيوتر ده بيتبعتوا معاها.
The words, as they are said	الكلام، زي ما بيتقال
(comes with the app)	(جاي مع البرنامج)
Sending…	بيبعت…
Write what happened, or your idea.	اكتب اللي حصل، أو فكرتك.
Write your email address, so the developer can answer.	اكتب إيميلك، عشان المطوّر يقدر يرد عليك.
A verse or hymn: يوحنا ٣ ١٦	آية أو ترنيمة: يوحنا ٣ ١٦
Hold to speak	دوس مطوّل واتكلم
Hold to speak, then let go	دوس مطوّل واتكلم، وبعدين سيب
The song's slides	شرائح الترنيمة
What was on the screen before	اللي كان على الشاشة قبل كده
Clear the screen	امسح الشاشة
Show the newest verse found	اعرض آخر آية اتلقت
The next item of the service plan	اللي بعده في ترتيب الخدمة
Title (optional): Announcements	العنوان (اختياري): إعلانات
The words to show: an announcement, prayer points…	الكلام اللي هيتعرض: إعلان، طلبات صلاة…
Find a book, or type يوحنا ٣ ١٦	دوّر على سفر، أو اكتب يوحنا ٣ ١٦
Testament	العهد
Any song or video	أي ترنيمة أو فيديو
Clear the search	امسح البحث
Find a hymn in your playlists	دوّر على ترنيمة في قوائمك
Remote sections	أقسام الريموت
Chapters	الأصحاحات
Close	اقفل
Not connected	مش متصل
Listen	استماع
Connect to the church computer	اتصل بكمبيوتر الكنيسة
Enter the PIN shown in Arabic Church Assistant, under Settings → Phone remote.	اكتب الرقم السري اللي ظاهر في البرنامج، في الإعدادات ← ريموت الموبايل.
PIN	الرقم السري
Connect	اتصل
The phone shows and moves what is on the projector: verses, song slides, videos and messages.	من الموبايل تعرض وتحرّك اللي على الداتا شو: آيات، شرائح ترانيم، فيديوهات ورسائل.
Works on the church Wi-Fi, or from any network with the link from the QR code.	بيشتغل على واي فاي الكنيسة، أو من أي شبكة باللينك اللي في كود الـQR.
A verse or a hymn to show	آية أو ترنيمة تعرضها
On the screen	على الشاشة
Playing	شغّال
Quieter	وطّي
Louder	علّي
Stop	وقّف
Newest	الأحدث
Found while listening	اتلقت وهو بيسمع
See all	الكل
Service plan	ترتيب الخدمة
Message on the screen	رسالة على الشاشة
Announcements, prayer points	إعلانات، طلبات صلاة
Show the message	اعرض الرسالة
Find a book or a verse	دوّر على سفر أو آية
Old Testament	العهد القديم
New Testament	العهد الجديد
العهد القديم · Old Testament	العهد القديم
العهد الجديد · New Testament	العهد الجديد
Books	الأسفار
On the screen now	على الشاشة دلوقتي
Search YouTube	دوّر في يوتيوب
Your playlists and the video database	قوائمك وقاعدة الفيديوهات
Find a hymn	دوّر على ترنيمة
From the video database	من قاعدة الفيديوهات
How to say it	تقولها إزاي
It follows the screen: a new slide or verse comes in by itself.	ماشي مع الشاشة: الشريحة أو الآية الجديدة بتيجي لوحدها.
Translate all	ترجم الكل
Previous	السابق
Screen	الشاشة
Translate	ترجمة
Show fewer	قلّل
Choose the verse	اختار الآية
Add to the plan	ضيف للترتيب
Added to the plan	اتضافت للترتيب
Connected	متصل
The screen is clear	الشاشة فاضية
Listening. Tap to stop.	بيسمع. دوس عشان توقّفه.
Not listening. Tap to start.	مش بيسمع. دوس عشان تبدأ.
Hold is off. Tap to stop the screen changing by itself.	الانتظار مقفول. دوس عشان الشاشة متتغيرش لوحدها.
Hold is on: nothing goes up by itself. Tap to turn it off.	الانتظار شغّال: مفيش حاجة بتطلع لوحدها. دوس عشان تقفله.
: its free plan gives up to 3 of them. Add them to your API.Bible app and paste its key here.	: الباقة المجانية بتديك لحد ٣ منها. ضيفها للتطبيق بتاعك في API.Bible والصق المفتاح بتاعه هنا.
Ready	جاهز
Not installed	مش متسطّب
Stopped	واقف
Starting…	بيبدأ…
Loading the model…	بيحمّل النموذج…
No speech model	مفيش نموذج كلام
Problem	مشكلة
🎤 Windows default microphone	🎤 مايك Windows الأساسي
the model on this PC	النموذج على الكمبيوتر ده
free	مجاني
offline	من غير نت
Online	أونلاين
Check again	شوف تاني
at the last word	عند آخر كلمة
as its words begin	أول ما كلامها يبدأ
Turn off	اقفل
No playlists yet.	لسه مفيش قوائم.
Classic Naskh, very readable (default)	نسخ كلاسيكي، واضح جداً (الأساسي)
Traditional book style	زي الكتب القديمة
Traditional, large letters	تقليدي، حروف كبيرة
Modern, clean	حديث وبسيط
Modern, light	حديث، خفيف
Modern, wide	حديث، عريض
Geometric Kufi	كوفي هندسي
This is the newest version.	دي أحدث نسخة.
Paste the new key	الصق المفتاح الجديد
Remove	شيل
Close settings	اقفل الإعدادات
Looking for a new version…	بيدوّر على نسخة جديدة…
Restarting…	بيقفل ويفتح من جديد…
Could not read the list.	مقدرش يقرا القائمة.
Testing…	بيجرّب…
Asking API.Bible…	بيسأل API.Bible…
Refreshing…	بيحدّث…
Only on the PC the app runs on.	بس على الكمبيوتر اللي البرنامج شغّال عليه.
On. The link changes when the app restarts (scan again then).	شغّال. اللينك بيتغير لما البرنامج يتقفل ويتفتح (امسحه تاني ساعتها).
Opening a new address…	بيفتح عنوان جديد…
Copied	اتنسخ
Follow along on your phone	تابع على موبايلك
Share	شارك
On screen	على الشاشة
QR code for this page	كود QR للصفحة دي
Scan it with the phone's camera.	امسحه بكاميرا الموبايل.
Scan it with the phone's camera. It works on any network.	امسحه بكاميرا الموبايل. بيشتغل على أي شبكة.
Scan it with the phone's camera. It works on the church Wi-Fi.	امسحه بكاميرا الموبايل. بيشتغل على واي فاي الكنيسة.
Link copied	اللينك اتنسخ
Nothing found.	ملقيناش حاجة.
Searching YouTube…	بيدوّر في يوتيوب…
Verse on the screen	آية على الشاشة
Song on the screen	ترنيمة على الشاشة
A video is playing	فيديو شغّال
A picture is showing	صورة معروضة
Nothing to translate	مفيش حاجة تتترجم
Being said	بيتقال دلوقتي
Enter the PIN first.	اكتب الرقم السري الأول.
Link expired	اللينك انتهى
Wrong PIN	الرقم السري غلط
Hymn named	اسمها اتقال
Asked for on the phone	اتطلبت من الموبايل
Heard sung	اتسمعت وهي بتترنم
From your playlists · it started by itself	من قوائمك · اشتغلت لوحدها
From your playlists · heard	من قوائمك · اتسمعت
Show this verse instead	اعرض الآية دي بدالها
The message is on the screen	الرسالة على الشاشة
Hold is on: nothing goes up by itself	الانتظار شغّال: مفيش حاجة بتطلع لوحدها
Hold is off	الانتظار مقفول
Stopped listening	الاستماع وقف
Play now	شغّل دلوقتي
In plan	في الترتيب
Removed from the plan	اتشالت من الترتيب
Already in your videos	موجود في فيديوهاتك
Added to your videos	اتضاف لفيديوهاتك
Not in your playlists.	مش في قوائمك.
No videos yet.	لسه مفيش فيديوهات.
When a song, a verse or a message is on the screen, its words come here with their translation.	لما تكون في ترنيمة أو آية أو رسالة على الشاشة، كلامها بيظهر هنا مع الترجمة.
Not listening right now: what is said comes here while the church computer listens.	مش بيسمع دلوقتي: اللي بيتقال بيظهر هنا لما كمبيوتر الكنيسة يكون بيسمع.
Not listening: what is said comes here while Arabic Church Assistant listens (Listen, at the top).	مش بيسمع: اللي بيتقال بيظهر هنا لما البرنامج يكون بيسمع (زرار الاستماع فوق).
Listening… what is said comes here.	بيسمع… اللي بيتقال هيظهر هنا.
Try again	جرّب تاني
Press Enter to show it on the screen.	دوس Enter عشان تعرضها على الشاشة.
No book by that name.	مفيش سفر بالاسم ده.
Microphone ready. Now hold the button while you speak.	المايك جاهز. دلوقتي دوس على الزرار وخليك دايس وانت بتتكلم.
Listening… let go to send	بيسمع… سيب الزرار عشان يبعت
Say a verse («يوحنا ٣ ١٦») or a hymn title	قول آية («يوحنا ٣ ١٦») أو اسم ترنيمة
Keep holding the microphone button while you speak.	خليك دايس على زرار المايك وانت بتتكلم.
Scan the QR code in Arabic Church Assistant, under Settings → Phone remote.	امسح كود الـQR اللي في البرنامج، من الإعدادات ← ريموت الموبايل.
Viewer	صفحة المتابعة
For anyone in church: what is on the screen and what is said, in English. No PIN, and it changes nothing.	لأي حد في الكنيسة: اللي على الشاشة واللي بيتقال، بالإنجليزي. من غير رقم سري، ومبيغيّرش أي حاجة.
QR code for the viewer	كود QR لصفحة المتابعة
Works on any network while "From any network" is on.	بتشتغل على أي شبكة طول ما «من أي شبكة» شغّال.
Works on the church Wi-Fi. Turn on "From any network" for a link that works anywhere.	بتشتغل على واي فاي الكنيسة. شغّل «من أي شبكة» عشان يبقى عندك لينك يشتغل من أي مكان.
no sound for a few seconds	مفيش صوت من كام ثانية
it stopped	وقف
Windows default microphone	مايك Windows الأساسي
Sent to the console.	اتبعتت للبرنامج.
The verse	الآية
Type the message first	اكتب الرسالة الأول
Tutorial	الشرح
What the app does and where to ask for help	البرنامج بيعمل إيه، وتطلب مساعدة منين
Show the tutorial again	اعرض الشرح تاني
Soniox hears much better than Google’s speech recognition	Soniox بيسمع أحسن بكتير من Google
, and understands Arabic and English at once, but costs 12 cents an hour.	، وبيفهم العربي والإنجليزي مع بعض، بس بيكلّف ١٢ سنت في الساعة.
Need help setting up Soniox? Press here	محتاج مساعدة في تجهيز Soniox؟ دوس هنا
Translate into	ترجم لـ
On the right	على اليمين
Settings sections	أقسام الإعدادات
Preview, ideas and phones	المعاينة والأفكار والموبايلات
Fold	اقفل
Open	افتح
Open all	افتح الكل
Off	مقفول
Auto	تلقائي
The app’s menus and help, and the tutorial.	لغة البرنامج، والشرح.
The app’s menus, buttons and help.	قوائم البرنامج وزراريره وشرحه.
What the app does and where to ask for help.	البرنامج بيعمل إيه، وتطلب مساعدة منين.
How the app hears the service.	البرنامج بيسمع الخدمة إزاي.
Hide its log	خبّي السجل
Free	مجاني
Offline	من غير نت
Hears best	بيسمع أحسن
Google’s speech recognition. Needs Google Chrome.	التعرف على الكلام بتاع Google. محتاج Google Chrome.
Needs an NVIDIA card (6 GB), Intel Arc or a fast processor. A 7 GB download.	محتاج كارت NVIDIA ‏(6 GB) أو Intel Arc أو معالج سريع. تحميل 7 GB.
Arabic and English, also mixed.	عربي وإنجليزي، وكمان مخلوطين.
About $0.12 an hour	حوالي ١٢ سنت في الساعة
Soniox key	مفتاح Soniox
It stays on this PC, and goes only to Soniox.	بيفضل على الكمبيوتر ده، ومبيروحش غير لـ Soniox.
It hears them better. About a third of a cent each time listening starts.	عشان يسمعها أحسن. حوالي تلت سنت كل مرة الاستماع يبدأ.
Need help with Soniox?	محتاج مساعدة في Soniox؟
The steps, with pictures of Soniox’s site.	الخطوات، بصور من موقع Soniox.
Open the steps	افتح الخطوات
Speech model	نموذج الكلام
Speak and watch its bar move. Best: a feed from the sound desk. To test with a recording: the console's microphone menu →	اتكلم وشوف الشريط بيتحرك. الأحسن: خط من مكسر الصوت. عشان تجرّب بتسجيل: قائمة المايك في البرنامج ←
Microphones	المايكات
This PC's sound — a video, Zoom, a stream	صوت الكمبيوتر ده — فيديو، زووم، بث
Language and timing	اللغة والتوقيت
Make a quiet microphone louder, for listening and for the recording.	علّي صوت المايك الواطي، للاستماع وللتسجيل.
Kept on this PC. Each service’s history (what was heard and shown) and the logs (60 days) are always kept.	محفوظة على الكمبيوتر ده. سجل كل خدمة (اللي اتسمع واللي اتعرض) وملفات السجل (٦٠ يوم) بيتحفظوا على طول.
About 11 MB an hour.	حوالي 11 MB في الساعة.
Keep the recordings for	خلّي التسجيلات لمدة
week	أسبوع
weeks	أسابيع
Weeks	الأسابيع
Fewer weeks	أسابيع أقل
More weeks	أسابيع أكتر
Helps the developer find what the app missed.	بتساعد المطوّر يعرف البرنامج فاته إيه.
Open a folder	افتح فولدر
Logs	ملفات السجل
Recordings	التسجيلات
The English under the Arabic, and English quotes.	الإنجليزي تحت العربي، والاقتباسات الإنجليزي.
Under the Arabic. Its initials show after each verse.	تحت العربي. اختصار الترجمة بيظهر بعد كل آية.
Found in any translation, and shown as the Arabic verse with the English under it.	بتتلقى في أي ترجمة، وبتتعرض الآية بالعربي والإنجليزي تحتها.
Keys for more translations	مفاتيح لترجمات أكتر
ESV key	مفتاح ESV
What goes on the screen by itself, without a click.	اللي بيطلع على الشاشة لوحده، من غير ما تدوس.
Verses	الآيات
A reference that is said, like «يوحنا ٣: ١٦», goes up by itself.	الشاهد اللي بيتقال، زي «يوحنا ٣: ١٦»، بيطلع لوحده.
The next verse goes up when it is read.	الآية اللي بعدها بتطلع لما تتقري.
Move on as each verse ends	انقل مع آخر كل آية
How early	بدري قد إيه
0 waits for the last word; 1 s is about two words before it.	٠ يستنى آخر كلمة؛ ١ ث حوالي كلمتين قبلها.
«العدد اللي بعده» or “next verse” moves to the next or the previous verse. A bare «اللي بعده» counts only during a reading.	«العدد اللي بعده» أو “next verse” بينقل للآية اللي بعدها أو اللي قبلها. و«اللي بعده» لوحدها بتتحسب بس وقت القراءة.
Songs	الترانيم
Off by default	مقفول في الأول
While a song’s words are on the screen, the slide being sung goes up. Off: the slides move with ← → or a click.	وكلام الترنيمة على الشاشة، الشريحة اللي بتترنم بتطلع. لو مقفول: الشرائح بتتحرك بـ ← → أو بدوسة.
When the next slide goes up	إمتى الشريحة اللي بعدها تطلع
It keeps time with the music, even when the words are not heard.	بيمشي مع إيقاع الموسيقى، حتى لو الكلام مش مسموع.
Quotes	الاقتباسات
A verse quoted without its reference makes a card.	الآية اللي بتتقتبس من غير شاهدها بتطلع في كارت.
Only clear quotes go up by themselves: about 6 words of the verse in a row. A few words can point to the wrong verse.	الاقتباسات الواضحة بس هي اللي بتطلع لوحدها: حوالي ٦ كلمات من الآية ورا بعض. كلمات قليلة ممكن توديك لآية غلط.
Said every service, so they are not taken as quotes: «باسم الآب والابن والروح القدس» should not bring up Matthew 28:19.	بتتقال كل خدمة، فمش بتتحسب اقتباسات: «باسم الآب والابن والروح القدس» مينفعش تطلّع متى ٢٨: ١٩.
Change the list	غيّر القائمة
Each is known by its first five words.	كل واحدة بتتعرف من أول خمس كلمات فيها.
Clear this list	امسح القائمة دي
Hymn titles said in the service, and their videos.	أسامي الترانيم اللي بتتقال في الخدمة، والفيديوهات بتاعتها.
Add a playlist	ضيف قائمة تشغيل
A YouTube playlist, or a single video. Saved on this PC.	قائمة تشغيل من يوتيوب، أو فيديو واحد. بتتحفظ على الكمبيوتر ده.
Hymn titles	أسامي الترانيم
How verses and songs look. The preview on the right follows each change.	شكل الآيات والترانيم. المعاينة اللي على اليمين بتتغير مع كل تغيير.
Text	الكتابة
The vowel marks over and under the letters.	الحركات اللي فوق وتحت الحروف.
Look	الشكل
Effect	الحركة
How one verse gives way to the next.	الآية بتسيب مكانها للي بعدها إزاي.
See it	شوفه
Plays the change in the preview on the right.	بيوريك الحركة في المعاينة اللي على اليمين.
Where the display opens, and what it shows after a verse.	العرض بيفتح فين، وبيظهر إيه بعد الآية.
Open the display when the app starts	افتح العرض لما البرنامج يفتح
«يوحنا ٣: ١٦» at the end of each verse.	«يوحنا ٣: ١٦» في آخر كل آية.
Cast to a TV	اعرض على تليفزيون
Chromecast or a smart TV	Chromecast أو تليفزيون سمارت
Opens the display in Chrome or Edge, which send it to a Chromecast or a TV on the same Wi-Fi. Keep that window open while it casts.	بيفتح العرض في Chrome أو Edge، وهما بيبعتوه لـ Chromecast أو تليفزيون على نفس الواي فاي. سيب النافذة دي مفتوحة طول ما هو بيبعت.
Cast the display	ابعت العرض للتليفزيون
A TV that takes a screen without a cable	تليفزيون بياخد الشاشة من غير سلك
On a Mac: Control Centre → Screen Mirroring → the Apple TV or AirPlay TV, then Use As Separate Display. Then pick it under Show the display on.	على الـMac: مركز التحكم ← Screen Mirroring ← الـApple TV أو تليفزيون AirPlay، وبعدين «Use As Separate Display». وبعد كده اختاره من «افتح العرض على».
On Windows: press Windows + K and pick the TV, then press Windows + P and choose Extend. Then pick it under Show the display on.	على Windows: دوس Windows + K واختار التليفزيون، وبعدين دوس Windows + P واختار «Extend». وبعد كده اختاره من «افتح العرض على».
The version, updates, and who made the app.	النسخة، والتحديثات، ومين عمل البرنامج.
. Free to share with other churches.	. مجاني، وتقدر تديه لكنائس تانية.
The app’s page ↗	صفحة البرنامج ↗
It downloads in the background, and goes in when the app is idle or at the next start.	بيتحمّل من ورا، وبيتسطّب لما البرنامج يكون فاضي أو المرة الجاية اللي يفتح فيها.
Check for updates	شوف لو في تحديثات
✓ Saved.	✓ اتحفظ.
Every display changes as you go.	كل شاشات العرض بتتغير على طول.
Something not working, or an idea that would help? It goes straight to the developer.	في حاجة مش شغالة، ولا عندك فكرة تساعد؟ بتوصل للمطوّر على طول.
What happened? What was said, and what came up (or didn’t)?	إيه اللي حصل؟ إيه اللي اتقال، وإيه اللي طلع (أو مطلعش)؟
What would help?	إيه اللي ممكن يساعد؟
What to tell the developer	عايز تقول إيه للمطوّر
with a PIN	برقم سري
no PIN	من غير رقم سري
For whoever runs the screen: verses, songs, the next slide, videos and messages.	للي ماسك الشاشة: الآيات، والترانيم، والشريحة اللي بعدها، والفيديوهات، والرسائل.
Advanced → Proceed	Advanced ← Proceed (متقدمة ← متابعة)
Scan it to follow along	امسحه عشان تتابع
For anyone in church: what is on the screen and what is said, translated as it is said. It changes nothing.	لأي حد في الكنيسة: اللي على الشاشة واللي بيتقال، مترجم وهو بيتقال. ومبيغيّرش أي حاجة.
Its link	اللينك بتاعها
Show it on the screen	اعرضه على الشاشة
It is on the screen	طلع على الشاشة
A big code on the display, for anyone in church to scan. Also in the console: Images → Display links.	كود كبير على شاشة العرض، أي حد في الكنيسة يقدر يمسحه. وموجود كمان في البرنامج: الصور ← لينكات على الشاشة.
Live translation in 21 languages	ترجمة مباشرة لـ ٢١ لغة
Each phone picks its own.	كل موبايل بيختار لغته.
+ 13 more	+ ١٣ لغة تانية
Display links	لينكات على الشاشة
A QR code on the screen that anyone can scan	كود QR على الشاشة أي حد يقدر يمسحه
Pictures	الصور المحفوظة
Show its QR code on the screen	اعرض الكود بتاعها على الشاشة
This PC is not on a network	الكمبيوتر ده مش متوصّل بشبكة
Viewer: follow along on a phone	صفحة المتابعة: تابع من الموبايل
Works on any network	بتشتغل من أي شبكة
Works on the church Wi-Fi	بتشتغل على واي فاي الكنيسة
QR code on the screen	كود QR على الشاشة
QR code	كود QR
The viewer’s QR code	كود صفحة المتابعة
as it is sung	مع الترنيم بالظبط
Verse	آية
Video	فيديو
Found	اتلقت
no video found yet	لسه ملقيناش فيديو
not in your playlists	مش في قوائمك
The video database has nothing by that name.	قاعدة الفيديوهات مفيهاش حاجة بالاسم ده.
Nothing in the video database begins exactly like that. The nearest: press Play if it is the one.	مفيش حاجة في قاعدة الفيديوهات بتبدأ بالظبط كده. الأقرب ليها: دوس «شغّل» لو هي دي.
The video database has it: press Play on the one you want.	موجودة في قاعدة الفيديوهات: دوس «شغّل» على اللي انت عايزه.
From the chorus	من القرار
Quit Arabic Church Assistant?	عايز تقفل Arabic Church Assistant؟
Arabic Church Assistant is listening. Stop listening and quit?	Arabic Church Assistant بيسمع دلوقتي. توقّف الاستماع وتقفل؟
The display window and the display links (OBS, other PCs) close too.	نافذة العرض ولينكات العرض (OBS، والكمبيوترات التانية) هيتقفلوا كمان.
Stop and quit	وقّف واقفل
Quit	اقفل
Cast the display to a TV	ابعت العرض لتليفزيون
The verses, songs and pictures on a TV with no cable: a Chromecast, a smart TV or a wireless screen.	الآيات والترانيم والصور على تليفزيون من غير سلك: Chromecast أو تليفزيون سمارت أو شاشة وايرلس.
Chromecast, Google TV, or a TV with Chromecast built in	Chromecast أو Google TV أو تليفزيون فيه Chromecast
The TV and this PC need to be on the same Wi-Fi.	لازم التليفزيون والكمبيوتر ده يكونوا على نفس الواي فاي.
Choose the TV	اختار التليفزيون
Stop casting	وقّف الإرسال
Keep this page open while you cast.	سيب الصفحة دي مفتوحة طول ما انت بتبعت.
This browser cannot cast by itself. Open this page in Google Chrome or Microsoft Edge, or use the next way.	المتصفح ده ميقدرش يبعت لوحده. افتح الصفحة دي في Google Chrome أو Microsoft Edge، أو استخدم الطريقة اللي بعدها.
Casting: the TV shows the display.	بيبعت دلوقتي: التليفزيون بيعرض الشاشة.
Connecting to the TV…	بيتصل بالتليفزيون…
Stopped casting.	الإرسال وقف.
A TV is ready.	في تليفزيون جاهز.
No TV found yet. It shows up here when it is on and on the same Wi-Fi.	لسه ملقيناش تليفزيون. هيظهر هنا لما يكون شغّال وعلى نفس الواي فاي.
No TV was chosen.	مختارتش تليفزيون.
No TV was found. Check that it is on and on the same Wi-Fi, or use the next way.	ملقيناش تليفزيون. اتأكد إنه شغّال وعلى نفس الواي فاي، أو استخدم الطريقة اللي بعدها.
Cast a tab from Chrome or Edge	ابعت تاب من Chrome أو Edge
Open the display in a new tab	افتح العرض في تاب جديد
In that tab, open the browser’s menu (⋮ or …) and choose	في التاب ده، افتح قائمة المتصفح (⋮ أو …) واختار
Cast…	إرسال… (Cast…)
In Chrome it is under	في Chrome هتلاقيها تحت
Cast, save and share	إرسال وحفظ ومشاركة (Cast, save and share)
Choose the TV. Keep that tab open while you cast.	اختار التليفزيون. سيب التاب ده مفتوح طول ما انت بتبعت.
A TV or adapter that takes a screen without a cable	تليفزيون أو جهاز بياخد الشاشة من غير سلك
and choose the TV (Miracast: many smart TVs and wireless display adapters).	واختار التليفزيون (Miracast: تليفزيونات سمارت كتير وأجهزة عرض وايرلس).
and choose	واختار
Extend	توسيع (Extend)
, so the TV is a second screen.	، عشان التليفزيون يبقى شاشة تانية.
In Settings → Display screen, choose the TV. The display opens there.	في الإعدادات ← شاشة العرض، اختار التليفزيون. العرض هيفتح عليه.
Open Control Center, choose	افتح مركز التحكم، واختار
Screen Mirroring	انعكاس الشاشة (Screen Mirroring)
, then the Apple TV or AirPlay TV.	، وبعدين الـApple TV أو تليفزيون AirPlay.
Choose	اختار
Use As Separate Display	استخدام كشاشة منفصلة (Use As Separate Display)
A smart TV with a web browser	تليفزيون سمارت فيه متصفح
Open this address in the TV’s browser, on the same Wi-Fi as this PC:	افتح العنوان ده في متصفح التليفزيون، على نفس الواي فاي اللي عليه الكمبيوتر ده:
Then make it full screen in the TV’s browser.	وبعدين خليه يملا الشاشة في متصفح التليفزيون.
This PC is not on a network right now.	الكمبيوتر ده مش متوصّل بشبكة دلوقتي.
The viewer’s QR code is showing	كود صفحة المتابعة معروض على الشاشة
There is no such link.	مفيش لينك بالاسم ده.
This PC is not on a network, so no phone can open the viewer. Connect it to the church Wi-Fi, or turn on "From any network" in Settings → Phone remote.	الكمبيوتر ده مش متوصّل بشبكة، فمفيش موبايل يقدر يفتح صفحة المتابعة. وصّله بواي فاي الكنيسة، أو شغّل «من أي شبكة» في الإعدادات ← ريموت الموبايل.
A book or a verse… يوحنا ٣: ١٦ · John 3:16	دوّر على سفر أو آية… يوحنا ٣: ١٦
Enter opens it, the verse ready to show	Enter بيفتحها، والآية جاهزة تتعرض
Enter opens the chapter	Enter بيفتح الأصحاح
This slide	الشريحة دي
Heard in the chorus	اتسمعت في القرار
Play this video	شغّل الفيديو ده
Next (→)	اللي بعده (→)
Next in the plan (N)	اللي بعده في الترتيب (N)
What comes next	اللي جاي بعد كده
Cast to a TV or another device	اعرض على تليفزيون أو جهاز تاني
A Chromecast, a smart TV, or a TV that takes a screen without a cable.	Chromecast، أو تليفزيون سمارت، أو تليفزيون بياخد الشاشة من غير سلك.
Cast…	اعرض على التليفزيون…
Cast the display to a TV or another device	اعرض الشاشة على تليفزيون أو جهاز تاني
Chromecast, smart TV, wireless display	Chromecast، تليفزيون سمارت، شاشة من غير سلك
The display on a TV or another device	الشاشة على تليفزيون أو جهاز تاني
Anyone in church can follow on a phone	أي حد في الكنيسة يقدر يتابع من الموبايل
Its QR code on the screen	الكود بتاعها على الشاشة
The newest first, each once. Click one to put it back on the screen.	الأحدث الأول، وكل حاجة مرة واحدة. دوس على أي واحدة ترجّعها على الشاشة.
Put it back on the screen	رجّعها على الشاشة
Put it back on the screen, from its first slide	رجّعها على الشاشة من أول شريحة
Put it back on the screen, whole	رجّعها على الشاشة كاملة
`;
  // strings with a number or a name in them
  const RX = [
    [/^(\d+) verses, one at a time \(→\)$/, '$1 آيات، واحدة واحدة (←)'],
    [/^Show verse (\d+)$/, 'اعرض الآية $1'],
    [/^Not on screen: (.+)$/, 'مش على الشاشة: $1'],
    [/^Shift\+click another verse to show (.+) to it\.$/, 'دوس Shift مع آية تانية عشان تعرض من $1 لحدها.'],
    [/^Message: (.*)$/, 'رسالة: $1'],
    [/^Speech: (.+)$/, (m, a) => 'الكلام: ' + t(a)],
    [/^testing: (.+)$/, 'تجربة: $1'],
    [/^PC sound: (.+)$/, 'صوت الكمبيوتر: $1'],
    [/^From another PC on this network: (.+)$/, 'من كمبيوتر تاني على نفس الشبكة: $1'],
    [/^([\d.]+) s before its words$/, '$1 ث قبل كلامها'],
    [/^([\d.]+) s after its words$/, '$1 ث بعد كلامها'],
    [/^Play its video: (.+)$/, 'شغّل الفيديو بتاعها: $1'],
    [/^slide (\d+) of (\d+)$/, 'شريحة $1 من $2'],
    [/^On screen: (.+)$/, 'على الشاشة: $1'],
    [/^Playing: (.+)$/, 'شغّال: $1'],
    [/^(\d+) on$/, 'شغّال: $1'],
    [/^1 setting matches “(.+)”\.$/, 'إعداد واحد فيه «$1».'],
    [/^(\d+) settings match “(.+)”\.$/, '$1 إعدادات فيها «$2».'],
    [/^Nothing matches “(.+)”\. Try another word\.$/, 'مفيش حاجة فيها «$1». جرّب كلمة تانية.'],
    [/^“(.+)” is on the right\.$/, '«$1» في العمود اللي على اليمين.'],
    [/^Could not cast: (.+)$/, 'مقدرش يبعت للتليفزيون: $1'],
    [/^See all \((\d+)\)$/, 'الكل ($1)'],
    [/^searched as «(.+)» \(YouTube had nothing for «(.+)»\)$/, 'دوّرنا على «$1» (يوتيوب ملقاش حاجة لـ «$2»)'],
    [/^searched as «(.+)»$/, 'دوّرنا على «$1»'],
    // a hymn card's note: what was heard, the song it is, and what the video database has (app.js hymnNote)
    [/^Heard: “(.+?)”\. It is not in your playlists\.\s*(?:It is the song «(.+?)»\.\s*)?(.*)$/, (m, h, song, rest) =>
      `اتسمع: «${h}». مش في قوائمك.` + (song ? ` دي ترنيمة «${song}».` : '') + (rest ? ' ' + t(rest) : '')],
    [/^The video database has (\d+) by that name: press Play on the one you want\.$/, 'قاعدة الفيديوهات فيها $1 بالاسم ده: دوس «شغّل» على اللي انت عايزه.'],
    [/^Heard: “(.+)” \(not heard clearly enough to play by itself\)$/, 'اتسمع: «$1» (متسمعش بوضوح كفاية عشان يشتغل لوحده)'],
    [/^Heard: “(.+)” \(said, but not announced as a hymn we are about to sing, so it did not play by itself: press Play\)$/, 'اتسمع: «$1» (اتقال، بس متعلنش إننا هنرنمها، فمشتغلتش لوحدها: دوس «شغّل»)'],
    [/^Heard: “(.+)”, the chorus$/, 'اتسمع: «$1»، القرار'],
    [/^Heard: “(.+)”$/, 'اتسمع: «$1»'],
    [/^From slide (\d+)$/, 'من شريحة $1'],
    [/^([\d.]+) s before$/, 'قبلها بـ $1 ث'],
    [/^([\d.]+) s after$/, 'بعدها بـ $1 ث'],
    // the phone's list of what was found: how it was found, and whether it went up (remote.html renderFound)
    [/^(Mentioned|Same chapter|Quoted|Next verse|Previous verse|Read on|Set prayer|Found)(, went up)?(, not sure)?$/, (m, how, up, unsure) => t(how) + (up ? '، وطلعت على الشاشة' : '') + (unsure ? '، مش أكيد' : '')],
    [/^(Hymn announced|Hymn named|Asked for on the phone|Heard sung): «(.+)»$/, (m, how, heard) => t(how) + ': «' + heard + '»'],
    [/^(\d+) slides$/, '$1 شرائح'],
    [/^Video database: ([\d,]+) hymns from (\d+) lists?\. Searched when an announced hymn is not in your playlists, and by the box below\.$/, 'قاعدة الفيديوهات: $1 ترنيمة من $2 قائمة. بندوّر فيها لما الترنيمة اللي اتعلنت متكونش في قوائمك، ومن المربع اللي تحت.'],
    [/^This PC: (.+) → (.+)$/, (m, a, b) => 'الكمبيوتر ده: ' + a + ' ← ' + t(b)],
    [/^Windows default microphone \((.+)\)$/, 'مايك Windows الأساسي ($1)'],
    [/^Everything this PC plays \((.+)\)$/, 'كل اللي الكمبيوتر ده بيشغّله ($1)'],
    [/^(\d+) translations: (\d+) on this PC, the ESV, (\d+) from API\.Bible \(list of (.+)\)\.$/, '$1 ترجمة: $2 على الكمبيوتر ده، وESV، و$3 من API.Bible (قائمة $4).'],
    [/^([\d.]+) s before the end$/, '$1 ث قبل الآخر'],
    [/^Version (.+) is ready\. It goes in the next time the app opens\.$/, 'النسخة $1 جاهزة، وهتتسطّب المرة الجاية اللي البرنامج يفتح فيها.'],
    [/^Version (.+) is out\. It downloads when listening stops\.$/, 'النسخة $1 نزلت، وهتتحمّل لما الاستماع يقف.'],
    [/^Version (.+) is out \((.+)\)\. Download it from GitHub\.$/, (m, v, w) => `النسخة ${v} نزلت (${t(w)}). نزّلها من GitHub.`],
    [/^Version (.+) is out\. Download it from GitHub\.$/, 'النسخة $1 نزلت. نزّلها من GitHub.'],
    [/^Version (.+) is out \((.+)\)\.$/, (m, v, w) => `النسخة ${v} نزلت (${t(w)}).`],
    [/^Version (.+) is out\.$/, 'النسخة $1 نزلت.'],
    [/^Downloading version (.+?)…(?: (\d+)%)?$/, (m, v, n) => `بيحمّل النسخة ${v}…${n ? ` ${n}%` : ''}`],
    [/^Checking version (.+)…$/, 'بيراجع النسخة $1…'],
    [/^Updating to (.+)…$/, 'بيحدّث لـ $1…'],
    [/^Updated to (.+) \(it was (.+)\)\.$/, 'اتحدّث لـ $1 (كان $2).'],
    [/^Could not update: (.+)$/, 'مقدرش يحدّث: $1'],
    [/^Version (.+)$/, 'النسخة $1'],
    [/^Verse: (.+)$/, 'الآية: $1'],
    [/^It could not start: (.+)$/, 'مقدرش يبدأ: $1'],
    [/^Listening to: (.+), in (.+)\. Click to change\.$/, (m, a, b) => `بيسمع من: ${t(a)}، ${t(b)}. دوس عشان تغيّر.`],
    [/^The input stopped \((.+)\)\. Reconnecting…$/, (m, a) => `الصوت الداخل وقف (${t(a)}). بيتصل تاني…`],
    [/^Not translated: (.+)$/, (m, a) => 'متترجمتش: ' + t(a)],
    [/^Translation paused: (.+)$/, (m, a) => 'الترجمة واقفة شوية: ' + t(a)],
    [/^Google Translate asked us to wait \(too many requests\)\.\s*(.*)$/, (m, a) => 'Google Translate طلب نستنى (طلبات كتير).' + (a ? ' ' + t(a) : '')],
    [/^It tries again by itself at (.+)\.$/, 'هيجرّب تاني لوحده الساعة $1.'],
    [/^Lost touch with Arabic Church Assistant: (.+)$/, 'الاتصال بالبرنامج اتقطع: $1'],
    [/^Microphone not allowed: (.+)$/, 'المايك مش مسموح: $1'],
    [/^Could not send: (.+)$/, 'مقدرش يبعت: $1'],
    [/^The microphone needs the secure address: (.+)$/, 'المايك محتاج العنوان الآمن: $1'],
    // 8 Dec 2026: the search's slide, the next-up preview, the History tab's once-each list
    [/^Slide (\d+) of (\d+)$/, 'شريحة $1 من $2'],
    // (under a song on the screen: lyWhereText)
    [/^Slide (\d+) of (\d+)\. ← → move between slides(\.|; the slide being sung is followed when it is heard\.)$/, (m, a, b, end) =>
      `شريحة ${a} من ${b}. ← → عشان تتنقل بين الشرائح` + (end === '.' ? '.' : '، والشريحة اللي بتترنم بتتتبع لوحدها لما تتسمع.')],
    [/^The chorus, slide (\d+) of (\d+)$/, 'القرار، شريحة $1 من $2'],
    [/^Heard in slide (\d+)$/, 'اتسمعت في شريحة $1'],
    [/^Next in the plan \(N\): (.+)$/, (m, x) => 'اللي بعده في الترتيب (N): ' + x],
    [/^Went on the screen \((\d+)\)$/, 'اللي اتعرض على الشاشة ($1)'],
    [/^In the order it went up \((\d+)\)$/, 'بالترتيب اللي اتعرض بيه ($1)'],
    [/^slides (\d+) to (\d+)$/, 'الشرائح من $1 لـ $2'],
    [/^slide (\d+)$/, 'شريحة $1'],
    [/^(\d+) times$/, (m, n) => (n === '2' ? 'مرتين' : +n <= 10 ? n + ' مرات' : n + ' مرة')],
    [/^Transcript \((\d+) sentences?\)$/, 'الكلام اللي اتقال ($1 جملة)'],
    [/^(\d+) shown$/, 'اتعرض $1'],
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
