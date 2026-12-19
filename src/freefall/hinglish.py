"""Requests in Hindi, and in Hindi mixed with English, as the English request
that means the same:

    "Notepad kholo"                         -> "open Notepad"
    "YouTube pe Arijit Singh ke gaane chalao" -> "play Arijit Singh ke gaane on YouTube"
    "awaaz thodi kam karo"                  -> "turn the volume down a little"
    "paanch minute baad chai yaad dilana"   -> "remind me in 5 minutes to chai"
    "नोटपैड खोलो"                             -> "open notepad"

Speech-to-text writes such a sentence in Latin or in Devanagari letters and
spells one word in many ways ("kholo", "khol do", "kholiye"). Each word is
brought to one form first. Then the verb, which Hindi puts last, says what is
wanted, and everything else is what it is wanted of.

No model and no guess: a sentence that does not fit is None, and goes on as
it was said. English sentences are None as well. Pure.
"""

from __future__ import annotations

import re
import unicodedata
from collections.abc import Callable

from . import phrases, sites
from .spoken import wording

MAX_CHARS = 300

# ------------------------------------------------------------- one spelling

# The form used below, then how else it is written. Endings that only say who
# is spoken to ("kholo", "kholiye", "khol dijiye") are dropped with the rest.
_LEXICON = """
khol: kholo kholna kholiye kholiyega kholie kholu kholun khole kholen kholdo kholdena khulo kholoo kohlo kolo khollo khul khulwao kholao
band: bandh bandd bund bnd bandkaro bandkar
chalu: chaloo chaalu shuru shuroo suru shuruu
chala: chalao chalaao chalaiye chalaye chalana chalaun chalado chalae chalwao chalaa
baja: bajao bajaao bajaiye bajana bajado
suna: sunao sunaao sunaiye sunana sunado sunwao sunna
laga: lagao lagaao lagaiye lagana lagado lagaa lagwao lagana
dikha: dikhao dikhaao dikhaiye dikhana dikhado dikhaa dikhlao dikhaye
kar: karo karna kariye karie kariyega kijiye kijie karen karein karde kardo kro krdo krna karoo karu karun karwao karvao karao kardena kardijiye kr
do: de dijiye dijie dena dedo dijiyega dede dijiega
lo: le lelo lena lijiye lelena lijie
likh: likho likhna likhiye likhdo likhe likhu likhwao likhdena
bata: batao bataao bataiye batana batado bataye bataa
bhej: bhejo bhejna bhejiye bhejdo bhejdena bhejiega
dhundh: dhundo dhoondo dhundho dhoondho dhund dhoond dhoondh dhundna dhoondhna dhundhna dhundiye khojo khoj khojna dhundhiye dhundhke
ja: jao jaao jaiye jana jaana jaiyega jaa
hata: hatao hataao hatado hataiye hatana mitao mita mitado mitana
badha: badhao badhaao badhado badhaiye badhana barhao barha badao badhaa
ghata: ghatao ghataao ghatado ghataiye ghatana
badal: badlo badaldo badalna badaliye badalo
ruk: ruko rukiye rukjao rukna rukja rukho
rok: roko rokna rokdo rokiye
kheench: kheencho khicho khincho khich khinch kheech kheecho kheenchlo khichlo kheenchna
padh: padho padhna padhiye padhdo parho padhke parh
yaad: yad yaadd
dila: dilao dilaana dilana dilado dilaiye dilaa dilaadena dilaana
dekh: dekho dekhna dekhiye dekhni dekhne
bana: banao banaao banado banaiye banaana banaye banate banati banta banti banayein
daal: dalo daalo daldo daaldo daalna dal daliye
daba: dabao dabaao dabado dabaiye dabana
seekh: seekho sikho seekhe sikhe seekhna sikhna seekhen
paka: pakao pakaye pakate pakana
khel: khelo khele khelte khelna
rakh: rakho rakhna rakhiye rakhdo
samjha: samjhao samjhaao samjhaiye samjhana samjhado
bol: bolo boliye bolna boldo keh kaho kehna kehdo kah
utha: uthao uthaao uthana uthaiye jagao jagana jaga uthado
chahiye: chaiye chahie chaahiye chahiyee
sakte: sakta sakti sakoge sakogi
mein: me mai mei men may
par: pe per pr upar_par
ka: kaa
ki: kii
ke: kay
ko: koo
se: sey
aur: or aor
phir: fir phr
kya: kyaa kia
hai: he h hay hain haii hae
ho: hoo
hoga: hogi honge rahega rahegi
kaun: kon kaon koun
kaunsa: konsa kaunsi konsi kaunse konse kon_sa
kab: kabb
kahan: kaha kahaan kidhar
kyun: kyu kyon kyoon kiyu kiyun
kaise: kese kaisey
kaisa: kaisi kesa kesi
kitna: kitni kitne kitnaa
yeh: ye yah yeah_ yehi
is: iss
isko: ise isse isey
usko: use_ us uss
mera: meri mere
mujhe: muje mujhko muj mujh
aap: ap
tum: tu tumhe
naya: nayi naye nai nyi nya new
agla: agli agle
pichla: pichli pichle pichhla
sab: saare sabhi saari sare sari sabkuch
thoda: thodi thodaa thora thori thoda_sa
bahut: bohot bahot bohut boht
pura: poora puri poori poore pure_
zyada: jyada zyaada jyaada zada
kam: kum kamm
tez: tej tez_
dhire: dheere dhima dheema dheemi dhimi dhime
niche: neeche nichey neechey nicche
upar: oopar uper ooper uppar
piche: peeche pichhe peechhe
aage: aagey agey
wapas: vapas waapas wapis vapis waapis
yahan: yaha yahaan yahin idhar
wahan: vahan waha
aaj: aj
kal: kall
parso: parson
subah: subha subeh savere
sham: shaam saam
dopahar: dopeher dupahar
raat: rat_
baje: bje bajey
baja_hai: baj
minute: minat minit mint minutes mints min
ghanta: ghante ghantey ghanti_ hour hours
second: sekand seconds sec
baad: bad_ baadh
tarikh: tareekh tarik taarikh date
din: dinn
awaz: awaaz aawaz aavaz aavaaz avaz awaj aawaj aavaj awaaj volume sound
roshni: raushni roshnee brightness
gana: gaana gaane gaanaa gaano ganey geet song songs music gaanon sangeet
mausam: mosam mausum weather
barish: baarish bearish_ barsaat
bhav: daam dam keemat kimat kimmat bhaav price rate
rupaye: rupay rupees rupee rupya rupye rupiya rupaiya inr
sona: sone gold_
chandi: silver_
temperature: tapman taapmaan taapman tapmaan garmi
kehte: kahte bolte kehta
doosra: dusra dusri doosri dusre doosre
khabar: khabre khabrein khabren samachar news
rasta: raasta raaste raste
naam: nam
matlab: mtlb arth
baare: bare_ bareme baarein
kavita: shayari kavitha poem
kahani: kahaani story
chutkula: chutkule joke jokes
chitthi: letter
computer: kampyutar pc
laptop: leptop
chhota: chota chhoti choti chhote chote
bada: badaa badi bade_
likha: likhaa
wala: wali wale vala vali vale
nahi: nahin nhi nahee nahii
kaam: kaam_
naam: nam
accha: acha achha achcha acche achhe achhi acchi
madad: maddat help
haan: han haa haanji hanji
haal: hal
galat: galt
koi: koyi
kuch: kuchh
saath: sath
tak: tk
taraf: tarf side
baayein: baaye baayi baen
daayein: daaye daayi daen
"""

# Said around a request, and nothing of it.
_FILLERS = frozenset(
    "please plz zara jara yaar yar bhai bhaiya ji na naa to toh arre are_ arey ab abhi jaldi ok okay acha accha haan han chalo sun suno bhi hi"
    " sirf bas_ dear sir boss_ freefall kripya kripaya meherbani"
    "".split()
)
# After the verb: "khol do", "khol dena", "khol sakte ho kya", "kholna hai".
_AFTER_VERB = frozenset(
    "do lo ja hai ho na kya sakte hun hoon tha chahiye ga ge gi please mujhe aap tum kar abhi jaldi ek_bar".split()
)

# Everyday computer words as Devanagari writes them.
_DEVANAGARI = {
    k: v
    for pair in """नोटपैड=notepad नोटपेड=notepad नोट्पैड=notepad ब्राउज़र=browser ब्राउजर=browser ब्रेव=brave ब्रैव=brave क्रोम=chrome फ़ायरफ़ॉक्स=firefox
    यूट्यूब=youtube यूटूब=youtube यूट्यूबपर=youtube गूगल=google व्हाट्सएप=whatsapp वाट्सएप=whatsapp व्हाट्सऐप=whatsapp वॉट्सऐप=whatsapp वॉट्सएप=whatsapp
    टेलीग्राम=telegram जीमेल=gmail ईमेल=email मेल=mail वॉल्यूम=volume वॉल्यूम्=volume वोल्यूम=volume साउंड=sound ब्राइटनेस=brightness स्क्रीनशॉट=screenshot स्क्रीन=screen
    शॉट=shot सेटिंग=settings सेटिंग्स=settings सेटिंगस=settings कैलकुलेटर=calculator केलकुलेटर=calculator कैलकुलेटर्=calculator विंडो=window विंडोज=windows विंडोज़=windows टैब=tab टेब=tab
    स्क्रॉल=scroll स्क्रोल=scroll सर्च=search ओपन=open क्लोज=close क्लोज़=close प्ले=play पॉज=pause पॉज़=pause स्टॉप=stop स्टार्ट=start सेव=save कॉपी=copy कापी=copy पेस्ट=paste कट=cut
    अनडू=undo डिलीट=delete प्रिंट=print सेलेक्ट=select ऑल=all मिनिमाइज=minimize मिनिमाइज़=minimize मैक्सिमाइज=maximize मैक्सिमाइज़=maximize फुल=full म्यूट=mute अनम्यूट=unmute ऑन=on ऑफ=off ऑफ़=off
    डार्क=dark लाइट=light नाइट=night मोड=mode वाईफाई=wifi वाईफ़ाई=wifi वाइफाइ=wifi ब्लूटूथ=bluetooth लैपटॉप=laptop कंप्यूटर=computer कम्प्यूटर=computer सिस्टम=system लॉक=lock रीस्टार्ट=restart
    शटडाउन=shutdown स्लीप=sleep डाउनलोड=downloads डाउनलोड्स=downloads डॉक्यूमेंट=documents डॉक्यूमेंट्स=documents फोल्डर=folder फ़ोल्डर=folder फाइल=file फ़ाइल=file पेज=page वेबसाइट=website
    वीडियो=video विडियो=video ट्यूटोरियल=tutorial टूटोरियल=tutorial कोर्स=course सॉन्ग=song म्यूजिक=music म्यूज़िक=music टाइमर=timer अलार्म=alarm रिमाइंडर=reminder मीटिंग=meeting टाइम=time डेट=date
    बैटरी=battery चार्ज=charge मैसेज=message कॉल=call फोटो=photo सेल्फी=selfie कैमरा=camera न्यूज़=news न्यूज=news वेदर=weather एक्सेल=excel वर्ड=word पेंट=paint इंजीनियर=engineer एआई=AI ए.आई.=AI
    रिफ्रेश=refresh बैक=back फॉरवर्ड=forward नेक्स्ट=next ज़ूम=zoom जूम=zoom क्लिक=click बटन=button एंटर=enter टाइप=type लिस्ट=list शॉपिंग=shopping नोट=note नोट्स=notes डेस्कटॉप=desktop ऐप=app एप=app
    स्टोर=store मैप=maps मैप्स=maps मिनट=minute सेकंड=second सेकेंड=second परसेंट=percent प्रतिशत=percent हेलो=hello हैलो=hello फ्रीफॉल=freefall फ्री=free फॉल=fall स्पॉटिफाई=spotify अमेज़न=amazon अमेज़ॉन=amazon
    फ्लिपकार्ट=flipkart न्यू=new बॉस=boss मॉर्निंग=morning ट्रांसलेट=translate इंग्लिश=english हिंदी=hindi हिन्दी=hindi समरी=summary एक=ek दो=do ऑफिस=office प्लीज=please प्लीज़=please
    सेट=set टर्न=turn टेक=take कैन=can यू=you दिस=this माय=my रिमाइंड=remind क्लोज्ड=closed कार=car बस=bas ट्रेन=train टिकट=ticket टिकट्स=tickets होटल=hotel फ्लाइट=flight मूवी=movie फिल्म=film फ़िल्म=film सीरीज=series
    यूट्यूबर=youtuber इंस्टाग्राम=instagram फेसबुक=facebook फ़ेसबुक=facebook ट्विटर=twitter लिंक्डइन=linkedin नेटफ्लिक्स=netflix टेलिग्राम=telegram जियो=jio चैटजीपीटी=chatgpt एक्सप्लोरर=explorer मैनेजर=manager टास्क=task
    कंट्रोल=control पैनल=panel पैड=pad प्रोग्राम=program नोटिफिकेशन=notification नोटिफिकेशंस=notifications हॉटस्पॉट=hotspot ब्लूटुथ=bluetooth वाइफाई=wifi वाईफाइ=wifi इंटरनेट=internet नेट=net वॉलपेपर=wallpaper माउस=mouse
    कीबोर्ड=keyboard प्रिंटर=printer स्पीकर=speaker माइक=mic हेडफोन=headphones पासवर्ड=password अकाउंट=account लॉगिन=login साइन=sign इंस्टॉल=install अनइंस्टॉल=uninstall अपडेट=update रीस्टोर=restore रीलोड=reload
    टीवी=tv रेडियो=radio एसी=ac स्क्रीनशॉट्स=screenshots पिक्चर=picture पिक्चर्स=pictures फोटोज=photos फ़ोटो=photo इमेज=image इमेजेस=images स्लाइड=slide शीट=sheet टेबल=table पीडीएफ=pdf लेटर=letter रिपोर्ट=report प्रोजेक्ट=project क्रिकेट=cricket स्कोर=score
    मैच=match रेसिपी=recipe जोक=joke लेक्चर=lecture क्लास=class पाइथन=python जावा=java कोडिंग=coding डेवलपर=developer डिज़ाइन=design डेटा=data साइंस=science मशीन=machine लर्निंग=learning
    दिल्ली=Delhi मुंबई=Mumbai मुम्बई=Mumbai बॉम्बे=Bombay कोलकाता=Kolkata चेन्नई=Chennai बैंगलोर=Bangalore बेंगलुरु=Bengaluru हैदराबाद=Hyderabad पुणे=Pune जयपुर=Jaipur लखनऊ=Lucknow कानपुर=Kanpur नागपुर=Nagpur इंदौर=Indore भोपाल=Bhopal
    पटना=Patna अहमदाबाद=Ahmedabad सूरत=Surat वडोदरा=Vadodara चंडीगढ़=Chandigarh गुड़गांव=Gurgaon गुरुग्राम=Gurugram नोएडा=Noida गाजियाबाद=Ghaziabad आगरा=Agra वाराणसी=Varanasi बनारस=Banaras अमृतसर=Amritsar लुधियाना=Ludhiana जालंधर=Jalandhar
    देहरादून=Dehradun शिमला=Shimla मनाली=Manali श्रीनगर=Srinagar जम्मू=Jammu रांची=Ranchi गुवाहाटी=Guwahati कोच्चि=Kochi गोवा=Goa मैसूर=Mysore उदयपुर=Udaipur जोधपुर=Jodhpur राजस्थान=Rajasthan पंजाब=Punjab हरियाणा=Haryana
    भारत=India इंडिया=India अमेरिका=America लंदन=London दुबई=Dubai मम्मी=Mummy पापा=Papa भैया=Bhaiya दीदी=Didi माँ=Maa मां=Maa साठ=60""".split()
    for k, v in [pair.split("=")]
}

_VOWELS = {
    "अ": "a",
    "आ": "aa",
    "इ": "i",
    "ई": "i",
    "उ": "u",
    "ऊ": "u",
    "ऋ": "ri",
    "ए": "e",
    "ऐ": "ai",
    "ओ": "o",
    "औ": "au",
    "ऑ": "o",
    "ऍ": "e",
    "ऎ": "e",
    "ऒ": "o",
}
_SIGNS = {
    "ा": "aa",
    "ि": "i",
    "ी": "i",
    "ु": "u",
    "ू": "u",
    "ृ": "ri",
    "े": "e",
    "ै": "ai",
    "ो": "o",
    "ौ": "au",
    "ॉ": "o",
    "ॅ": "e",
    "ॆ": "e",
    "ॊ": "o",
}
_CONSONANTS = {
    "क": "k", "ख": "kh", "ग": "g", "घ": "gh", "ङ": "n", "च": "ch", "छ": "chh", "ज": "j", "झ": "jh", "ञ": "n", "ट": "t", "ठ": "th",
    "ड": "d", "ढ": "dh", "ण": "n", "त": "t", "थ": "th", "द": "d", "ध": "dh", "न": "n", "प": "p", "फ": "ph", "ब": "b", "भ": "bh",
    "म": "m", "य": "y", "र": "r", "ल": "l", "ळ": "l", "व": "v", "श": "sh", "ष": "sh", "स": "s", "ह": "h",
}  # fmt: skip
_DOTTED = {"k": "k", "kh": "kh", "g": "g", "j": "z", "d": "d", "dh": "dh", "ph": "f", "y": "y"}


def latin(text: str) -> str:
    """Devanagari as people write it in Latin letters ("खोलो" -> "kholo").
    Everything else stays."""

    def word(m: re.Match[str]) -> str:
        w = unicodedata.normalize("NFC", m[0])
        if w in _DEVANAGARI:
            return _DEVANAGARI[w]
        # [consonant, vowel or None for the silent one]
        parts: list[list[str | None]] = []
        for ch in unicodedata.normalize("NFD", w):
            if ch in _CONSONANTS:
                parts.append([_CONSONANTS[ch], None])
            elif ch == "़" and parts:
                parts[-1][0] = _DOTTED.get(parts[-1][0] or "", parts[-1][0])
            elif ch in _SIGNS and parts:
                parts[-1][1] = _SIGNS[ch]
            elif ch == "्" and parts:
                parts[-1][1] = ""
            elif ch in _VOWELS:
                parts.append(["", _VOWELS[ch]])
            elif ch in "ंँ":
                parts.append(["n", ""])
            elif "०" <= ch <= "९":
                parts.append([str(ord(ch) - ord("०")), ""])
        out = []
        for i, (c, v) in enumerate(parts):
            if v is None:
                # The silent "a" is not said at the end, nor between a vowel
                # and a consonant with a vowel of its own: "kar-o", "not-pad".
                last = i == len(parts) - 1
                before = i > 0 and parts[i - 1][1] != ""
                after = i + 1 < len(parts) and parts[i + 1][1] not in (None, "")
                v = "" if (last and i > 0) or (before and after and i > 0) else "a"
            out.append((c or "") + v)
        return re.sub(r"aa(?=[aeiou]|$)", "a", "".join(out))

    return re.sub(r"[\u0900-\u0963\u0966-\u097f]+", word, text.replace("।", "."))


_DEVA = re.compile(r"[\u0900-\u097f]")


def _in_english(text: str) -> str:
    """The English words in it that were written in Devanagari ("नोटपैड"), in
    English; the Hindi stays as it is."""

    def word(m: re.Match[str]) -> str:
        return _DEVANAGARI.get(unicodedata.normalize("NFC", m[0]), m[0])

    text = re.sub(r"[\u0900-\u0963\u0966-\u097f]+", word, text.replace("।", "."))
    return re.sub(r"\bt v\b", "tv", re.sub(r"\ba i\b", "AI", text, flags=re.I), flags=re.I)


def _words() -> dict[str, str]:
    out: dict[str, str] = {}
    for line in _LEXICON.strip().splitlines():
        form, _, rest = line.partition(":")
        for w in (form, *rest.split()):
            out.setdefault(w.rstrip("_").replace("_", " ") if not w.endswith("_") else w, form.replace("_", " "))
    return out


_FORMS = _words()


def _short(word: str) -> str:
    """A word however long its vowels are written: "vaapas" is "wapas"."""
    for letters, to in (("aa", "a"), ("ee", "i"), ("oo", "u"), ("v", "w"), ("ph", "f"), ("z", "j"), ("chh", "ch")):
        word = word.replace(letters, to)
    return re.sub(r"(.)\1+", r"\1", word)


_SHORT: dict[str, str] = {}
for _w, _f in _FORMS.items():
    _SHORT.setdefault(_short(_w), _f)


def _form(word: str) -> str:
    """The one spelling of a word that was written in Devanagari."""
    if word in _FORMS:
        return _FORMS[word]
    # Short ones are other words: "kaam" is work and "kam" is less.
    return _SHORT.get(_short(word), word) if len(word) >= 5 else word


# Hindi that no English sentence has: with one of these it is worth a look.
_HINDI = frozenset(
    "khol band chalu chala baja suna laga dikha kar likh bata bhej dhundh hata badha ghata badal ruk kheench padh yaad dila dekh daal daba"
    " rakh samjha bol utha chahiye sakte mein hai kaun kaunsa kahan kyun kaise kaisa kitna yeh isko mujhe naya agla pichla sab thoda niche upar"
    " piche wapas aage kya kab baje tarikh awaz mausam barish khabar rasta matlab kavita kahani chutkula madad haal galat aaj kal parso subah sham"
    " raat ka ki ke ko rok seekh paka khel bhav rupaye doosra kehte lo ja bana naam tum aap mera ghanta tez zyada dhire baare roshni accha yahan wahan gana nahi haan".split()
)


def known_word(word: str) -> bool:
    """A Hindi word of the lexicon, or an English one that it knows in
    Devanagari letters."""
    key = word.lower()
    if _DEVA.search(word):
        return unicodedata.normalize("NFC", word) in _DEVANAGARI or _form(latin(word)) in _HINDI
    return _FORMS.get(key, key) in _HINDI


class _Said:
    """The words of a sentence: as they were said, and in one spelling."""

    def __init__(self, words: list[tuple[str, str]]):
        self.words = words

    @classmethod
    def of(cls, text: str) -> _Said:
        out = []
        for w in re.findall(r"[^\s,;!?।“”\"]+", _in_english(text)):
            bare = w.strip(".:'’-()")
            if not bare:
                continue
            key = bare.lower()
            out.append((bare, _form(latin(bare)) if _DEVA.search(bare) else _FORMS.get(key, key)))
        return cls(out)

    def __len__(self) -> int:
        return len(self.words)

    def __getitem__(self, i):
        return _Said(self.words[i]) if isinstance(i, slice) else self.words[i][1]

    def __bool__(self) -> bool:
        return bool(self.words)

    @property
    def forms(self) -> list[str]:
        return [f for _, f in self.words]

    @property
    def plain(self) -> str:
        return " ".join(self.forms)

    @property
    def text(self) -> str:
        """As it was said, and in the letters it was written in: what to type
        and what to look for."""
        return " ".join(w for w, _ in self.words)

    @property
    def latin(self) -> str:
        """In Latin letters: the names of apps, folders and people."""
        return latin(self.text)

    def without(self, *drop: str) -> _Said:
        return _Said([w for w in self.words if w[1] not in drop])

    def has(self, *any_of: str) -> bool:
        return any(f in any_of for f in self.forms)

    def trim(self) -> _Said:
        """Without what is only said around it, and what only ties it to the verb."""
        words = list(self.words)
        while words and (words[0][1] in _FILLERS or words[0][1] in ("mujhe", "aur", "phir", "kya", "aap", "tum")):
            words.pop(0)
        while words and (words[-1][1] in _FILLERS or words[-1][1] in ("ko", "ka", "ki", "ke", "se", "ek", "thoda")):
            words.pop()
        return _Said(words)


# ------------------------------------------------------------------ the verb

# English verbs people put "karo" after: "open karo", "search kar do".
_ENGLISH = {
    "open": "khol", "launch": "khol", "start": "chalu", "on": "chalu", "enable": "chalu", "activate": "chalu", "chalu": "chalu",
    "close": "band", "exit": "band", "quit": "band", "off": "band", "disable": "band", "band": "band", "bandh": "band",
    "play": "play", "search": "search", "google": "search", "find": "search", "type": "likh", "write": "likh", "note": "note",
    "send": "bhej", "message": "message", "msg": "message", "whatsapp": "message", "text": "message", "ping": "message", "call": "call", "phone": "call", "email": "email", "mail": "email",
    "show": "dikha", "tell": "bata", "increase": "badha", "up": "badha", "high": "badha", "tez": "badha", "zyada": "badha", "loud": "badha",
    "badha": "badha", "upar": "upar", "niche": "niche", "kam": "ghata", "low": "ghata", "down": "ghata", "decrease": "ghata", "reduce": "ghata",
    "dhire": "ghata", "slow": "ghata", "ghata": "ghata", "set": "set", "scroll": "scroll", "click": "daba", "press": "daba", "select": "select",
    "add": "daal", "remind": "yaad", "set_": "set", "change": "badal", "switch": "badal", "badal": "badal", "yaad": "yaad",
    "bada": "bada", "chhota": "chhota", "wapas": "wapas", "back": "wapas", "full": "full", "pura": "full",
    "translate": "translate", "anuvad": "translate", "anuvaad": "translate", "summarize": "summary", "summarise": "summary", "explain": "samjha",
    "read": "padh", "remove": "hata", "delete": "hata", "shut": "band", "madad": "madad", "bas": "ruk", "cancel": "cancel",
}  # fmt: skip
# These mean the same in English, with what they are done to.
_SAME = frozenset(
    "copy paste cut undo redo save print refresh reload minimize minimise maximize maximise mute unmute lock restart reboot shutdown"
    " sleep pause resume stop zoom download upload rename install uninstall restore share reply forward sign log snap hibernate".split()
)
_VERBS = {
    "khol", "band", "chalu", "chala", "baja", "suna", "laga", "dikha", "likh", "bata", "bhej", "dhundh", "ja", "hata", "badha", "ghata",
    "badal", "ruk", "rok", "kheench", "padh", "dila", "dekh", "bana", "daal", "daba", "rakh", "samjha", "bol", "utha", "chahiye",
}  # fmt: skip


def _split_verb(said: _Said) -> tuple[str, _Said] | None:
    """(what is wanted, of what): the last verb with nothing but its endings
    after it, or the first one when the sentence begins with it."""
    forms = said.forms

    def verb_at(i: int) -> tuple[str, int, int] | None:
        """(verb, where it starts, where it ends)"""
        f = forms[i]
        if f == "kar":
            if i and (forms[i - 1] in _ENGLISH or forms[i - 1] in _SAME):
                return _ENGLISH.get(forms[i - 1], forms[i - 1]), i - 1, i + 1
            return "kar", i, i + 1
        if f == "lo" and i and forms[i - 1] in ("screenshot", "photo", "selfie", "note", "shot", "likh"):
            return ("note" if forms[i - 1] in ("note", "likh") else "kheench"), i, i + 1
        if f == "do" and i and forms[i - 1] in ("message", "msg", "reply", "summary", "jawab"):
            return _ENGLISH.get(forms[i - 1], forms[i - 1]), i - 1, i + 1
        return (f, i, i + 1) if f in _VERBS else None

    for i in range(len(forms) - 1, -1, -1):
        if forms[i] == "kar" and i and forms[i - 1] in _VERBS - {"band", "chalu"}:
            continue  # "dhundh kar do"
        found = verb_at(i)
        if found is None:
            if forms[i] in _AFTER_VERB or forms[i] in _FILLERS:
                continue
            break
        verb, start, _ = found
        if verb == "ja" and start and forms[start - 1] in ("ruk", "ho"):
            continue
        return verb, said[:start]
    # "kholo Notepad", "search karo AI news"
    for start in range(min(2, len(forms))):
        if forms[start] in _FILLERS:
            continue
        first = verb_at(start)
        end = start + 1
        if first is None and start + 1 < len(forms) and forms[start + 1] == "kar":
            first = verb_at(start + 1)
            end = start + 2
        if first is None:
            break
        rest = said[end:]
        while rest and rest[0] in ("do", "lo", "na", "hai"):
            rest = rest[1:]
        return (first[0], rest) if rest else None
    return None


# -------------------------------------------------------------- what it is of

_SITE_WORD = re.compile(
    r"^(?:you\s?tube|google|amazon|flipkart|spotify|wikipedia|maps|google maps|gmail|facebook|instagram|twitter|linkedin|github|netflix|chrome|brave"
    r"|browser|internet|net|web|bing|reddit|myntra|whats\s?app|telegram)$"
)
_TOGGLE = re.compile(
    r"\b(?:mode|wi\s?fi|bluetooth|hotspot|night light|location|vpn|battery saver|focus assist|do not disturb|airplane|flight|dark|light|captions?"
    r"|subtitles?|notifications?|clipboard history|storage sense|magnifier|narrator|game bar|transparency(?: effects)?)\b"
)
_MUSIC = re.compile(r"\b(?:gana|song|songs|music|bhajan|playlist|album|ghazal|qawwali|beats|aarti|remix)\b")
_FILM = re.compile(
    r"\b(?:video|videos|film|filme|movie|tutorial|tutorials|lecture|lectures|course|trailer|serial|episode|match)\b"
)
_THIS = frozenset("yeh is isko this it usko".split())
_SCREEN_THINGS = frozenset("window tab app page file folder program".split())
_COMPUTERS = frozenset("computer laptop system machine".split())


def _place(args: _Said) -> tuple[str, _Said]:
    """("youtube", the rest) of "YouTube par lofi beats"."""
    forms = args.forms
    for i, f in enumerate(forms):
        if f in ("par", "mein") and i:
            for n in (2, 1):
                if i - n >= 0 and _SITE_WORD.match(" ".join(forms[i - n : i])):
                    rest = _Said(args.words[: i - n] + args.words[i + 1 :])
                    return args[i - n : i].text, rest.trim()
    return "", args


def _of(args: _Said) -> str:
    """The words for an English sentence: "AI engineer course ka tutorial" ->
    "AI engineer course tutorial"; "ke gaane" stays, as one searches for it."""
    return re.sub(r"\s+", " ", args.trim().text).strip()


def _name(args: _Said) -> str:
    """`_of` for a name that is looked for on this computer: an app, a folder,
    a window, a person."""
    return latin(_of(args))


def _topic(args: _Said) -> str:
    """What something is about, without the words that tie it: "baarish ke
    baare mein" -> "baarish"."""
    a = args.trim()
    if a.has("baare"):
        i = a.forms.index("baare")
        head = a[: i - 1] if i and a.forms[i - 1] in ("ke", "mera") else a[:i]
        tail = a[i + 1 :]
        if tail and tail.forms[0] == "mein":
            tail = tail[1:]
        a = _Said(head.words + tail.words).trim()
    return _of(a)


def _numbers(args: _Said) -> int | None:
    for f in args.forms:
        if (n := _number(f)) is not None:
            return n
    return None


_COUNT = {
    w: n
    for n, names in {
        0: "zero shunya", 1: "ek one", 2: "do two", 3: "teen tin three", 4: "char chaar four", 5: "paanch panch paach five",
        6: "chhe chheh chhah che chah six", 7: "saat seven", 8: "aath ath eight", 9: "nau nine", 10: "das dus ten", 11: "gyarah eleven",
        12: "barah baarah twelve", 15: "pandrah pandra fifteen", 20: "bees bis twenty", 25: "pachees pachchis", 30: "tees tis thirty",
        40: "chalis chaalis forty", 45: "paintalis", 50: "pachaas pachas pachaasa fifty", 60: "saath_ sixty", 70: "sattar seventy",
        75: "pachhattar", 80: "assi eighty", 90: "nabbe ninety", 100: "sau hundred",
    }.items()
    for w in names.split()
}  # fmt: skip


def _number(word: str) -> int | None:
    if m := re.fullmatch(r"(\d{1,3})(?:%|st|nd|rd|th)?", word):
        return int(m[1])
    return _COUNT.get(word)


# ------------------------------------------------------------ times of a day

_UNIT = {"minute": "minute", "ghanta": "hour", "second": "second"}
_PART = {"subah": "am", "dopahar": "pm", "sham": "pm", "raat": "pm"}


def _when(args: _Said) -> tuple[str, str, _Said] | None:
    """("in", "5 minutes", the rest) or ("at", "8 am tomorrow", the rest)."""
    forms = args.forms
    for i, f in enumerate(forms):
        if f in _UNIT and i:
            half = forms[i - 1] == "aadha" or forms[i - 1] == "aadhe"
            n = _number(forms[i - 1])
            if n is None and not half:
                continue
            start, end = i - 1, i + 1
            while end < len(forms) and forms[end] in ("baad", "mein", "ke", "ka", "ki", "ke_baad", "tak"):
                end += 1
            length = "half an hour" if half and f == "ghanta" else f"{n} {_UNIT[f]}{'' if n == 1 else 's'}"
            return "in", length, _Said(args.words[:start] + args.words[end:])
    for i, f in enumerate(forms):
        if f == "baje" and i:
            n, start = _number(forms[i - 1]), i - 1
            half = start and forms[start - 1] in ("saadhe", "sadhe", "saade", "sade")
            if n is None or not 0 < n <= 24:
                clock = re.fullmatch(r"(\d{1,2}):(\d{2})", args.words[i - 1][0])
                if not clock:
                    continue
                at = clock[0]
            else:
                at = f"{n}:30" if half else str(n)
            start -= 1 if half else 0
            part = day = ""
            while start and forms[start - 1] in (*_PART, "kal", "aaj", "ko", "ke", "ki"):
                start -= 1
                part = _PART.get(forms[start], part)
                day = "tomorrow" if forms[start] == "kal" else day
            hour = n if n is not None else int(at.split(":")[0])
            if part == "pm" and forms[i - 1] and hour == 12 and "raat" in forms[start:i]:
                part = "am"
            end = i + 1
            while end < len(forms) and forms[end] in ("ka", "ke", "ki", "liye", "par", "ko", "mein"):
                end += 1
            at = " ".join(x for x in (at, part if hour <= 12 else "", day) if x)
            return "at", at, _Said(args.words[:start] + args.words[end:])
    return None


def _remind(args: _Said) -> str | None:
    """ "paanch minute baad chai yaad dilana" """
    args = args.without("yaad", "mujhe", "reminder", "alarm", "timer", "ki", "liye", "set", "ek")
    found = _when(args)
    if found is None:
        return None
    how, time, rest = found
    rest = rest.trim()
    while rest and rest[len(rest) - 1] in ("hai", "ho", "hoga"):
        rest = rest[: len(rest) - 1]
    what = _of(rest)
    if not what:
        return f"remind me in {time}" if how == "in" else f"set an alarm for {time}"
    return f"remind me in {time} to {what}" if how == "in" else f"remind me at {time} to {what}"


def _clock(args: _Said) -> str | None:
    """A timer or an alarm: "5 minute ka timer", "subah 7 baje ka alarm"."""
    found = _when(args.without("timer", "alarm", "mujhe", "liye", "set", "ek"))
    if found is None:
        return None
    how, time, rest = found
    what = _of(rest.trim())
    if how == "in":
        return f"set a timer for {time}" + (f" for {what}" if what else "")
    return f"set an alarm for {time}" + (f" to {what}" if what else "")


# -------------------------------------------------------------- what to answer


def _little(args: _Said) -> str:
    return " a little" if args.has("thoda") else " a lot" if args.has("bahut", "zyada") else ""


def _level(args: _Said, up: bool | None) -> str | None:
    """Volume and brightness, up, down, or to a level."""
    what = "volume" if args.has("awaz") else "brightness" if args.has("roshni") or args.plain == "screen" else ""
    if not what or args.has("tv", "radio", "ac", "fan", "pankha"):
        return None
    n = _numbers(args.without("awaz", "roshni"))
    if n is not None and n <= 100:
        if up is None or args.has("par", "tak"):
            return f"set the {what} to {n}"
        return f"turn the {what} {'up' if up else 'down'} by {n}"
    if args.has("full", "pura", "maximum", "max"):
        return f"set the {what} to max"
    if up is None:
        return None
    return f"turn the {what} {'up' if up else 'down'}{_little(args)}"


def _is_app(text: str) -> bool:
    name = text.lower()
    return name in phrases.APPS or bool(sites.site(text)) or name in ("settings", "whatsapp", "camera", "photos")


def _open(args: _Said) -> str | None:
    a = args.trim().without("mera")
    forms = a.forms
    if not a:
        return None
    if a.has("tab") and a.has("naya", "ek", "another"):
        return "open a new tab"
    if a.has("window") and a.has("naya", "ek", "another"):
        return "open a new window"
    if a.has("tab") and a.has("pichla", "band"):
        return "reopen the closed tab"
    place, rest = _place(a)
    if place and rest:
        if re.match(r"(?:chrome|brave|browser|internet|net|web)$", place.lower()):
            return (
                f"open {_of(rest)}" if sites.site(_of(rest)) or sites.address(_of(rest)) else f"search for {_of(rest)}"
            )
        return _watch(rest, place, "open") or f"search {place} for {_of(rest)}"
    if _FILM.search(a.plain) and len(a) > 1:
        return _watch(a, "", "open")
    if forms[-1] in ("setting", "settings"):
        name = _name(a[:-1])
        return f"open {name} settings" if name else "open settings"
    # "Work naam ka folder", "budget wali file"
    if a.has("naam"):
        i = forms.index("naam")
        return f"open {_name(a[:i])}"
    words = a.without("wala", "ko")
    return f"open {_name(words)}"


def _watch(args: _Said, place: str, how: str) -> str | None:
    """A video or a song: what to look for, and where."""
    a = args.trim().without("koi", "ek", "accha")
    plain = a.plain
    if place and re.sub(r"\s", "", place.lower()) not in ("youtube", "spotify"):
        return None
    if m := (
        re.search(r"\b(tutorials?|videos?|lectures?|trailer|movie|film)\b", plain) or re.search(r"\b(course)\b", plain)
    ):
        kind = m[1]
        if kind != "course" or not place:
            i = a.forms.index(kind)
            topic = _topic(_Said(a.words[:i] + a.words[i + 1 :]).without("youtube", "you", "tube"))
            topic = re.sub(r"\s+(?:ka|ki|ke)$", "", topic).strip()
            kind = "movie" if kind == "film" else kind
            if topic:
                many = kind.endswith("s") or how == "show"
                return f"{'show me' if many else how} {'' if many else 'a '}YouTube {kind} about {topic}"
    what = _of(a.without("youtube", "you", "tube") if not place else a)
    if not what:
        return None
    if how == "play" and a.plain in ("gana", "gana wagera"):
        return "play some music"
    where = place or "YouTube"
    return f"search {where} for {what}" if how == "show" else f"play {what} on {where}"


def _play(args: _Said) -> str | None:
    a = args.trim().without("koi", "ek", "accha", "mera", "kuch", "sa", "si")
    plain = a.plain
    if args.has("timer", "alarm"):
        return _clock(args)
    if not a or plain in ("gana", "video"):
        return "play some music" if plain != "video" else None
    if a.has("chutkula"):
        return "tell me a joke"
    if a.has("kahani"):
        return "tell me a story"
    if a.has("khabar"):
        return "latest news"
    if _TOGGLE.search(plain) and not _MUSIC.search(plain):
        return f"turn on {_name(a)}"
    if a.has("wallpaper", "background"):
        return "change the wallpaper"
    if a.has("agla", "next") and a.has("gana"):
        return "next song"
    if a.has("pichla", "previous") and a.has("gana"):
        return "previous song"
    place, rest = _place(a)
    if place and rest:
        return _watch(rest, place, "play") or f"play {_of(rest)} on YouTube"
    if place:
        return f"open {place}"
    if _MUSIC.search(plain) or _FILM.search(plain):
        return _watch(a, "", "play")
    return None


def _search(args: _Said) -> str | None:
    place, rest = _place(args.trim())
    what = _topic(rest.without("search"))
    if not what:
        return None
    if rest.has("file", "folder") and not place:
        name = _name(rest.without("file", "folder", "naam", "mera", "ka", "ki", "wala"))
        return f"find the file {name}" if name else None
    if place and re.match(r"(?:chrome|brave|browser|internet|net|web)$", place.lower()):
        place = "Google"
    return f"search {place} for {what}" if place else f"search for {what}"


_NOW = re.compile(r"\b(?:time|samay|waqt|baje|baja hai|ghadi)\b")


def _about(args: _Said) -> str | None:
    """Things to know: the time, the day, the battery, the weather."""
    plain = args.plain
    when = " tomorrow" if args.has("kal") else " today" if args.has("aaj") else ""
    if args.has("barish"):
        where = _where(args)
        return f"will it rain{when}{where}"
    if args.has("mausam", "temperature"):
        return f"weather{_where(args)}{when}"
    if args.has("tarikh"):
        return "what is the date tomorrow" if args.has("kal") else "what is the date today"
    if args.has("din") and args.has("kaunsa", "kya", "aaj", "kal"):
        return "what day is tomorrow" if args.has("kal") else "what day is it today"
    if args.has("battery", "charge", "charging"):
        return "how much battery is left"
    if args.has("khabar"):
        return "latest news"
    if args.has("chutkula"):
        return "tell me a joke"
    if args.has("kahani"):
        topic = _topic(args.without("kahani", "ek", "koi"))
        return f"tell me a story about {topic}" if topic else "tell me a story"
    if _NOW.search(plain) and not args.has("kab"):
        if not re.search(r"\b\d{1,2}\b", plain) and len(args) <= 8:
            return "what time is it"
    return None


def _where(args: _Said) -> str:
    """ " in Delhi" of "Delhi ka mausam kaisa hai"."""
    drop = {
        "aaj", "kal", "mausam", "barish", "temperature", "kitna", "kaisa", "hai", "ka", "ki", "ke", "mein", "kya", "hoga", "ho", "rahe", "raha", "rahi", "par", "ko", "abhi", "bata",
        "dikha", "mujhe", "yahan", "google", "search", "kar", "batao", "do", "report", "update", "kaise", "subah", "sham", "raat", "ab",
    }  # fmt: skip
    left = [w for w in args.words if w[1] not in drop and w[1] not in _FILLERS]
    return f" in {latin(' '.join(w for w, _ in left))}" if left else ""


def _type(args: _Said) -> str | None:
    """Writing: the words themselves, or something for the model to write."""
    a = args.trim()
    if not a:
        return None
    where = ""
    forms = a.forms
    for i, f in enumerate(forms):
        if f in ("mein", "par") and i:
            for n in (2, 1):
                name = " ".join(forms[max(0, i - n) : i])
                if i - n >= 0 and re.fullmatch(
                    r"(?:note ?pad|word ?pad|(?:ms )?word|excel|sticky notes?|onenote|document)", name
                ):
                    where = a[i - n : i].text
                    a = _Said(a.words[: i - n] + a.words[i + 1 :]).trim()
                    break
            if where:
                break
    # "kal doodh lana hai" after "likho": as it was said
    into = f" in {where}" if where else ""
    for word, english in (
        ("kavita", "poem"),
        ("kahani", "story"),
        ("chitthi", "letter"),
        ("essay", "essay"),
        ("nibandh", "essay"),
        ("application", "application"),
        ("arzi", "application"),
        ("patra", "letter"),
        ("speech", "speech"),
        ("bhashan", "speech"),
        ("paragraph", "paragraph"),
        ("email", "email"),
        ("note", "note"),
    ):
        if a.has(word):
            topic = _topic(a.without(word, "ek", "chhota", "koi", "naya"))
            topic = re.sub(r"^(?:par|ki|ka)\s+|\s+(?:par|ki|ka|ke)$", "", topic).strip()
            kind = f"write {'an' if english[0] in 'ae' else 'a'} {english}"
            return f"{kind}{f' about {topic}' if topic else ''}{into}"
    text = _of(a) if where else a.text
    return f"type {text}{into}" if text else None


_SAYS = frozenset("ki that bol saying".split())


def _message(args: _Said, kind: str) -> str | None:
    """ "mummy ko WhatsApp par message bhejo ki main late aaunga" """
    forms = args.forms
    if "ko" not in forms:
        return None
    at = forms.index("ko")
    who = args[:at].trim()
    if who.has("par") or not who or len(who) > 4:
        return None
    rest = args[at + 1 :]
    email = kind == "email" or rest.has("email", "mail")
    words, text = [], []
    for i, f in enumerate(rest.forms):
        if f in _SAYS or rest.words[i][0].endswith(":"):
            text = rest.words[i + 1 :]
            break
        words.append(rest.words[i])
    said = _Said(text).text
    if not said:
        left = _Said(words).without(
            "whatsapp",
            "whats",
            "app",
            "telegram",
            "par",
            "message",
            "msg",
            "email",
            "mail",
            "ek",
            "bhej",
            "likh",
            "kar",
            "do",
            "mein",
            "bol",
        )
        said = left.text
    if not said:
        return None
    if email:
        return f"write an email to {who.latin} saying {said}"
    via = "Telegram" if args.has("telegram") else "WhatsApp"
    return f"message {who.latin} on {via} saying {said}"


def _close(args: _Said) -> str | None:
    a = args.trim().without("mera", "ko")
    plain = a.plain
    if not a:
        return "stop"
    if a.has("sab") and (len(a) <= 2 or a.has("window", "windows", "app", "apps")):
        return "close everything"
    if a.has("awaz"):
        return "mute"
    if a.has("timer", "alarm", "reminder"):
        return "cancel the timer"
    if plain in ("gana", "video", "film", "movie") or (a.has("gana") and len(a) <= 2):
        return "pause the music"
    if a[-1] in _COMPUTERS or plain in ("shut down", "power"):
        return "shut down the computer"
    if a[0] in _THIS or plain in ("window", "tab", "page", "app"):
        thing = next((f for f in a.forms if f in ("tab", "page")), "")
        return "close this tab" if thing else "close this window"
    if _TOGGLE.search(plain):
        return f"turn off {_name(a)}"
    return f"close {_name(a)}"


def _turn_on(args: _Said) -> str | None:
    a = args.trim().without("mera", "ko")
    plain = a.plain
    if args.has("timer", "alarm"):
        return _clock(args)
    if not a:
        return None
    if a.has("awaz"):
        return "unmute"
    if plain in ("gana", "video"):
        return "play"
    if a.has("dictation", "likhna"):
        return "dictate"
    if a[-1] in _COMPUTERS and a.has("phir", "dobara"):
        return "restart the computer"
    if _TOGGLE.search(plain):
        return f"turn on {_name(a)}"
    return f"open {_name(a)}"


def _go(args: _Said) -> str | None:
    a = args.trim()
    if a.has("wapas", "piche", "back"):
        return "go back"
    if a.has("aage", "forward"):
        return "go forward"
    if a.has("niche", "bottom"):
        return "scroll to the bottom" if a.has("sabse", "ekdam", "end") else "scroll down"
    if a.has("upar", "top"):
        return "scroll to the top" if a.has("sabse", "ekdam") else "scroll up"
    if a.plain in ("so", "sleep mode mein", "sleep"):
        return "put the computer to sleep"
    if a.has("agla", "next") and a.has("tab", "slide", "page"):
        return f"next {'tab' if a.has('tab') else 'slide' if a.has('slide') else 'page'}"
    if a.has("pichla", "previous") and a.has("tab", "slide", "page"):
        return f"previous {'tab' if a.has('tab') else 'slide' if a.has('slide') else 'page'}"
    if a.has("doosra") and a.has("window", "app"):
        return "switch window"
    name = _name(a.without("par", "mein", "ke", "andar"))
    if name.lower() in phrases.PLACES or re.search(r"\bfolder$", name, re.I):
        return f"open {name}"
    return f"go to {name}" if name and _is_app(name) else None


def _same(verb: str, args: _Said) -> str | None:
    a = args.trim().without("ko", "mera")
    plain = a.plain
    this = not a or a[0] in _THIS
    if verb in ("minimize", "minimise"):
        return "show the desktop" if a.has("sab") else "minimize this window"
    if verb in ("maximize", "maximise"):
        return "maximize this window"
    if verb in ("shutdown", "restart", "reboot", "lock", "sleep", "hibernate"):
        return {
            "shutdown": "shut down the computer",
            "lock": "lock the computer",
            "sleep": "put the computer to sleep",
            "hibernate": "put the computer to sleep",
        }.get(verb, "restart the computer")
    if verb in ("log", "sign"):
        return None
    if verb in ("pause", "resume", "stop"):
        return verb if this or a.has("gana", "video") else None
    if verb in ("refresh", "reload"):
        return "refresh the page"
    if verb in ("copy", "paste", "cut", "undo", "redo", "save", "print", "mute", "unmute"):
        if verb in ("copy", "cut") and a.has("sab", "all"):
            return f"select all and {verb}"
        if verb == "save" and a.has("naam"):
            return f"save this as {_name(a[: a.forms.index('naam')].without('yeh', 'isko', 'is', 'file'))}"
        return (
            verb
            if this
            or plain in ("file", "yahan", "awaz", "page", "document")
            or verb in ("paste", "undo", "redo", "mute", "unmute")
            else None
        )
    if verb == "zoom":
        return "zoom in" if not a.has("out") else "zoom out"
    if verb == "uninstall" and a:
        return f"uninstall {_name(a.without('app'))}"
    return f"{verb} {_of(a)}" if a else verb


def _act(verb: str, args: _Said) -> str | None:
    """The English request for one verb and what it is of."""
    a = args.trim()
    plain = a.plain
    if args.has("yaad") or verb in ("yaad", "dila"):
        return _remind(args)
    if verb == "khol":
        return _open(args)
    if verb == "band":
        return _close(args)
    if verb == "chalu":
        return _turn_on(args)
    if verb in ("chala", "baja", "suna", "laga", "play"):
        if verb in ("suna", "chala") and (plain in ("yeh", "isko", "padh", "yeh padh") or a.has("padh")):
            return "read this aloud"
        if verb == "suna" and (found := _about(args)):
            return found
        if verb == "laga" and a.has("baayein", "left", "daayein", "right"):
            return f"snap the window {'left' if a.has('baayein', 'left') else 'right'}"
        if found := _play(args):
            return found
        name = _of(a.without("ko"))
        if not name:
            return "play" if verb in ("chala", "baja", "play") else None
        return f"open {latin(name)}" if verb == "chala" and _is_app(latin(name)) else f"play {name}"
    if verb in ("badha", "ghata"):
        if a.has("text", "font", "akshar", "likhai"):
            return "zoom in" if verb == "badha" else "zoom out"
        return _level(args, verb == "badha")
    if verb in ("set", "rakh", "kar"):
        if args.has("timer", "alarm"):
            return _clock(args)
        if found := _level(args, None):
            return found
        if verb == "kar":
            return _done(args)
        return None
    if verb in ("upar", "niche"):
        if found := _level(args, verb == "upar"):
            return found
        if a.has("window", "yeh", "isko") and not a.has("page", "scroll") and verb == "niche":
            return "minimize this window"
        return _go(_Said([*args.words, (verb, verb)])) if not a or a.has("scroll", "page", "sabse", "thoda") else None
    if verb == "scroll":
        return _go(args) if args.has("upar", "niche", "top", "bottom") else "scroll down"
    if verb == "ja":
        return _go(args)
    if verb == "wapas":
        return "go back" if not a or plain == "page" else None
    if verb == "bada":
        return "zoom in" if a.has("text", "font", "page") else "maximize this window"
    if verb == "chhota":
        return "zoom out" if a.has("text", "font", "page") else "minimize this window"
    if verb == "full":
        return _level(_Said([*args.words, ("full", "full")]), None) or ("full screen" if a.has("screen") else None)
    if verb in ("search", "dhundh"):
        return _search(args)
    if verb in ("dikha", "dekh"):
        return _show(args, verb)
    if verb == "bata":
        return _tell(args)
    if verb == "likh":
        if a.has("shopping", "list"):
            return _listed(args)
        if "ko" in args.forms and a.has("email", "mail", "message", "whatsapp"):
            return _message(args, "email" if a.has("email", "mail") else "message")
        return _type(args)
    if verb == "note":
        what = _of(a.without("note"))
        return f"make a note that {what}" if what else None
    if verb in ("bhej", "message", "email", "bol"):
        return _message(args, "email" if verb == "email" else "message")
    if verb == "call":
        who = _name(a.without("ko", "par", "whatsapp"))
        return f"call {who} on WhatsApp" if who else None
    if verb in ("kheench",):
        return "take a photo" if a.has("photo", "selfie") and not a.has("screen") else "take a screenshot"
    if verb == "daal":
        return "put the computer to sleep" if a.has("sleep") else _listed(args) if a.has("list") else None
    if verb in ("daba", "select"):
        if a.has("sab", "all"):
            return "select all"
        name = _name(a.without("par", "button", "ko", "key"))
        if re.fullmatch(r"(?:enter|escape|tab|space|delete|backspace)", name.lower()):
            return f"press {name.lower()}"
        return f"{'select' if verb == 'select' else 'click'} {name}" if name else None
    if verb == "badal":
        if plain in ("window", "app"):
            return "switch window"
        return "next tab" if plain == "tab" else f"change the {_name(a)}" if a else None
    if verb == "hata":
        if not a or a[0] in _THIS:
            return "press delete"
        return f"uninstall {_name(a.without('app'))}" if a.has("app") else None
    if verb == "bana":
        return _make(args)
    if verb == "padh":
        return "read this aloud" if not a or a[0] in _THIS or a.has("page") else None
    if verb == "samjha":
        topic = _topic(args)
        return "explain this" if not a or a[0] in _THIS else f"explain {topic}" if topic else None
    if verb == "summary":
        return "summarize this"
    if verb == "translate":
        to = next(
            (
                name
                for word, name in (("hindi", "Hindi"), ("english", "English"), ("angrezi", "English"))
                if a.has(word)
            ),
            "Hindi",
        )
        what = _of(a.without("hindi", "english", "angrezi", "mein", "yeh", "isko", "is"))
        return f"translate {what or 'this'} to {to}"
    if verb == "utha":
        return _clock(args)
    if verb in ("ruk", "rok"):
        return "stop" if not a else "pause" if a.has("gana", "video", "film") else None
    if verb == "cancel":
        return "cancel the timer" if a.has("timer", "alarm") else "stop"
    if verb == "madad":
        return "what can you do"
    if verb == "chahiye":
        return None
    if verb in _SAME:
        return _same(verb, args)
    return None


_PLAIN_ENGLISH = re.compile(r"^[\w' ]+$")


def _done(args: _Said) -> str | None:
    """Only "karo": what stands before it says what. "dark mode karo"."""
    a = args.trim()
    plain = a.plain
    if m := re.search(r"\bzoom (in|out)$", plain):
        return f"zoom {m[1]}"
    if a.has("screenshot"):
        return "take a screenshot"
    if plain in ("full screen", "fullscreen"):
        return "full screen"
    if _TOGGLE.search(plain) and len(a) <= 4:
        return f"turn on {_name(a)}"
    if a.has("reply", "jawab"):
        return None
    if a and a[-1] in _SAME:
        return _same(a[-1], a[:-1])
    return None


def _show(args: _Said, verb: str) -> str | None:
    a = args.trim().without("mujhe")
    if found := _about(args):
        return found
    if a.has("desktop"):
        return "show the desktop"
    if a.has("list", "notes") and not a.has("video"):
        return f"show my {_name(a.without('mera', 'sab'))}"
    if a.has("rasta", "direction", "directions"):
        to = _of(
            a.without(
                "rasta", "ka", "ki", "ke", "tak", "jane", "direction", "directions", "google", "maps", "par", "mein"
            )
        )
        return f"directions to {to}" if to else None
    if a.has("folder"):
        return f"open {_name(a)}"
    if a.has("photo", "photos", "picture", "pictures", "image", "images", "tasveer"):
        of = _of(
            a.without("photo", "photos", "picture", "pictures", "image", "images", "tasveer", "ka", "ki", "ke", "mera")
        )
        return f"show me pictures of {of}" if of else "open Pictures"
    place, rest = _place(a)
    if place and rest:
        return _watch(rest, place, "show") or f"search {place} for {_of(rest)}"
    if _FILM.search(a.plain) or _MUSIC.search(a.plain):
        return _watch(a, "", "play" if verb == "dekh" else "open")
    name = _name(a)
    return f"open {name}" if name and _is_app(name) else None


def _tell(args: _Said) -> str | None:
    if found := _about(args):
        return found
    a = args.trim().without("mujhe")
    if a.has("matlab"):
        what = _of(a.without("matlab", "ka", "kya", "hai"))
        return f"what does {what} mean" if what else None
    if a.has("baare"):
        topic = _topic(a)
        return f"tell me about {topic}" if topic else None
    if found := _question(a):
        return found
    what = _of(a)
    return f"tell me about {what}" if what else None


def _listed(args: _Said) -> str | None:
    """ "shopping list mein doodh daalo" """
    a = args.trim()
    forms = a.forms
    if "list" not in forms:
        return None
    i = forms.index("list")
    name = _name(a[:i].without("mera", "ek")) or "shopping"
    what = _of(a[i + 1 :].without("mein", "par"))
    return f"add {what} to my {name} list" if what else None


def _make(args: _Said) -> str | None:
    a = args.trim().without("mera", "ek")
    if a.has("folder"):
        name = _name(a.without("folder", "naya", "naam", "ka", "ki", "desktop", "par", "mein"))
        return f"make a folder called {name}" if name else "make a new folder"
    if a.has("kavita", "kahani", "email", "chitthi", "essay"):
        return _type(args)
    return None


# ----------------------------------------------------------------- questions

_HOW_TO = {
    "bana": "make", "khol": "open", "likh": "write", "chala": "use", "laga": "set", "band": "close", "hata": "remove", "badal": "change", "lo": "get", "daal": "add",
    "seekh": "learn", "paka": "cook", "khel": "play", "bhej": "send", "dhundh": "find", "ja": "go to", "badha": "increase", "ghata": "reduce", "karte": "do", "kar": "do",
}  # fmt: skip
_GOLD = {"sona": "gold", "chandi": "silver"}
_IS = r"(?:hai|tha|thi|the|hoga|ho|hota hai|hoti hai|hote hai|hua|hui|hue)"
_ASKS: tuple[tuple[re.Pattern[str], str], ...] = tuple(
    (re.compile(p), e)
    for p, e in (
        (rf"^(?P<x>.+?) (?:ka|ki|ke) matlab(?: kya)?(?: {_IS})?$", "what does {x} mean"),
        (rf"^(?P<x>.+?) (?:ka|ki|ke) bhav(?: kya| kitna)?(?: {_IS})?$", "price of {x}"),
        (rf"^(?P<x>.+?) kitna (?:ka|ki|ke) {_IS}$", "price of {x}"),
        (rf"^(?P<x>.+?) kya {_IS}$", "what is {x}"),
        (rf"^kya {_IS} (?P<x>.+)$", "what is {x}"),
        (rf"^(?P<x>.+?) kaun {_IS}$", "who is {x}"),
        (rf"^kaun {_IS} (?P<x>.+)$", "who is {x}"),
        (rf"^(?P<x>.+?) kahan(?: par)? {_IS}$", "where is {x}"),
        (rf"^(?P<x>.+?) kab {_IS}$", "when is {x}"),
        (rf"^(?P<x>.+?) kitna {_IS}$", "how much is {x}"),
    )
)


def _question(said: _Said) -> str | None:
    a = said.trim()
    plain = a.plain
    sums = re.fullmatch(
        r"(\d+) (aur|plus|minus|guna|into|times|bhag|divided by) (\d+)(?: (?:kitna|kya))?(?: (?:hota|hote))?(?: (?:hai|hoga))?",
        plain,
    )
    if sums:
        how = {"aur": "plus", "guna": "times", "into": "times", "bhag": "divided by"}.get(sums[2], sums[2])
        return f"{sums[1]} {how} {sums[3]}"
    if m := re.fullmatch(
        r"(\d+) (?:ka|ki|ke) (\d+)(?:%| ?percent| ?pratishat)?(?: (?:kitna|kya))?(?: (?:hota|hai|hoga))*", plain
    ):
        return f"{m[2]} percent of {m[1]}"
    if a.has("mera") and a.has("naam") and a.has("kya"):
        return "what is my name"
    if re.fullmatch(r"(?:mera) naam (\w+)(?: (\w+))? hai", plain) and not a.has("kya"):
        return f"my name is {_Said(a.words[2:-1]).latin}"
    if a.has("screen") and a.has("kya") and len(a) <= 7:
        return "what is on my screen"
    if re.fullmatch(r"(?:yeh|is page|is|isko)(?: (?:mein|par))? kya (?:hai|likha hai)", plain):
        return "what is on my screen"
    if m := re.match(r"(?P<x>.+?) ko (?P<to>hindi|english|angrezi) (?:mein )?kya (?:kehte|bol)", plain):
        n = len(m["x"].split())
        return f"translate {a[:n].text} to {'Hindi' if m['to'] == 'hindi' else 'English'}"
    if m := re.match(
        r"(?:ek |(?P<n>[\d.,]+) )?(?P<money>dollar|euro|pound|dirham|yen|riyal|usd|gbp|aed)s? (?:ka |ke |ki )?(?:kitna )?(?:kitna )?rupaye?",
        plain,
    ):
        return f"{m['n'] or 1} {m['money']} in rupees"
    if "kaise" in a.forms[1:]:
        i = a.forms.index("kaise")
        verbs = [f for f in a.forms[i + 1 :] if f in _HOW_TO]
        if verbs or a.forms[i + 1 :]:
            return f"how to {_HOW_TO[verbs[0]] + ' ' if verbs else ''}{_of(a[:i])}".strip()
    for pattern, english in _ASKS:
        if m := pattern.match(plain):
            # As it was said, not in the one spelling.
            start = len(plain[: m.start("x")].split())
            x = a[start : start + len(m["x"].split())].trim()
            if len(x) > 1 and x[0] in _THIS:
                x = _Said([("this", "yeh"), *x[1:].words])
            x = _Said([(_GOLD.get(f, w), f) for w, f in x.words])
            # "India ka pradhan mantri" -> the words stay; "ka" in between is "of".
            return english.format(x=_of(x)) if x and not (len(x) == 1 and x[0] in _THIS) else None
    return None


_TALK: tuple[tuple[re.Pattern[str], str], ...] = tuple(
    (re.compile(p), e)
    for p, e in (
        (
            r"(?:(?:hello|hi|hey|namaste|freefall) )*(?:aap |tum )?(?:kaise|kaisa) (?:ho|hai)(?: (?:aap|tum))?",
            "how are you",
        ),
        (
            r"(?:(?:hello|hi|hey|aur) )*(?:kya haal(?: chaal)?(?: hai)?|kya chal raha hai|sab theek(?: hai)?)",
            "how are you",
        ),
        (r"(?:aap|tum) (?:kaun|kya) (?:ho|hai)|(?:tumhara|aapka|apka|tera) naam kya hai", "who are you"),
        (
            r"(?:aap |tum )?(?:kya )+kar sakte(?: (?:ho|hai))?|(?:meri |mera )?madad(?: kar)?(?: do)?|main kya (?:bol|pooch|puch)\w*(?: sakte| sakta)?.*",
            "what can you do",
        ),
        (r"(?:bahut )?(?:shukriya|dhanyavaad|dhanyavad|dhanyawad)(?: .*)?", "thank you"),
        (
            r"(?:yeh |nahi )?galat(?: hai| kiya| kar diya)?(?: .{0,12})?|(?:maine )?(?:yeh )?nahi (?:bola|kaha)(?: tha)?",
            "that's wrong",
        ),
        (
            r"ruk(?: ja)?(?: ruk(?: ja)?)?|bas(?: kar| karo)?|rehne do|chhod do|chod do|chup(?: raho| ho ja| kar)?|mat kar",
            "stop",
        ),
        (r"(?:haan|han|ha|ji|ji haan|haan ji|theek hai|thik hai|sahi hai|bilkul)(?: (?:kar|karo|do|ji))*", "yes"),
        (r"(?:nahi|mat|rehne de)(?: (?:kar|yeh|nahi|chahiye))*", "no"),
        (
            r"(?:bahut |kya baat hai |wah )*(?:accha|badhiya|mast|shandar|shaandar|zabardast|wah|kya baat hai)(?: (?:kiya|hai|kaam|yaar))*",
            "great",
        ),
        (r"(?:alvida|phir milenge|shubh ratri)", "good night"),
        (r"(?:shubh prabhat|suprabhat)", "good morning"),
    )
)


# ------------------------------------------------------------------ sentences

_AND = frozenset({"aur", "phir", "and"})
_AFTER_THAT = (("uske", "baad"), ("iske", "baad"))
# "Brave khol ke do" only asks politely; "Brave khol ke YouTube chalao" goes on.
_KE = frozenset({"ke", "kar", "karke"})
_POLITELY = frozenset({"do", "dikha", "dena"})


def _words_after(said: _Said) -> str | None:
    """The verb stands in the middle, and what to write or to say after it:
    "Notepad mein likho kal doodh lana hai", "mummy ko message bhejo ki main
    late aaunga"."""
    forms = said.forms
    if (
        forms
        and forms[0] == "likh"
        and len(said) > 1
        and not said.has("ko", "email", "kavita", "kahani", "chitthi", "essay", "note", "list")
    ):
        text = said[1:]
        while text and text[0] in ("do", "na", "ki", "kar"):
            text = text[1:]
        return f"type {text.text}" if text else None
    for i in range(1, len(forms)):
        before, rest = said[:i], said[i:]
        # "ek email likho boss ko ki main late aaunga"
        if forms[i] in ("likh", "bhej", "kar") and "ko" not in before.forms and "ko" in rest.forms:
            kind = "email" if before.has("email", "mail") else "message" if before.has("message", "msg") else ""
            at = rest.forms.index("ko")
            who, text = rest[1:at].without("do", "na"), rest[at + 1 :]
            if text and text[0] in _SAYS:
                text = text[1:]
            if kind and who and text and len(who) <= 4:
                where = [w for w in before.words if w[1] in ("whatsapp", "telegram", "par")]
                return _message(_Said([*who.words, ("ko", "ko"), *where, ("ki", "ki"), *text.words]), kind)
        if forms[i] in _SAYS and (split := _split_verb(before)) is not None:
            verb, args = split
            text = rest[1:]
            if not text:
                return None
            if verb in ("bhej", "message", "email", "bol", "likh") and "ko" in args.forms:
                kind = "email" if verb == "email" or args.has("email", "mail") else "message"
                return _message(_Said([*args.words, ("ki", "ki"), *text.words]), kind)
            if verb in ("likh", "note") and not args.has("ko"):
                return _type(_Said([*args.words, *text.words])) if verb == "likh" else f"make a note that {text.text}"
            if verb == "rakh" and args.has("yaad"):
                return f"remember that {text.text}"
            if verb in ("dila", "yaad"):
                return _remind(_Said([*args.words, *text.words]))
            return None
        if forms[i] == "kar" and i > 2 and before.has("ko") and _ENGLISH.get(forms[i - 1]) in ("message", "email"):
            text = rest[1:]
            while text and text[0] in ("do", "na", "ki"):
                text = text[1:]
            if text:
                return _message(_Said([*said.words[: i - 1], ("ki", "ki"), *text.words]), _ENGLISH[forms[i - 1]])
        if forms[i] == "likh":
            text = rest[1:]
            while text and text[0] in ("do", "lo", "na", "ki", "kar"):
                text = text[1:]
            if text and not all(f in _AFTER_VERB for f in text.forms):
                if before.has("ko") and before.has("email", "mail", "message", "msg"):
                    kind = "email" if before.has("email", "mail") else "message"
                    return _message(_Said([*before.words, ("ki", "ki"), *text.words]), kind)
                return _type(_Said([*before.words, *text.words]))
            return None
    return None


def _clause(said: _Said) -> str | None:
    """One thing asked for, in English, or None."""
    plain = said.plain
    for pattern, english in _TALK:
        if pattern.fullmatch(plain):
            return english
    if re.search(r"\bkitna (?:baja|baje|time|samay)\b|^(?:baja|baje) kitna\b", plain):
        return "what time is it"
    # What this computer can tell of itself (this_pc.py).
    if said.has(*_COMPUTERS) and said.has("slow", "dhire", "hang", "atak", "lag"):
        return "why is my computer slow"
    if re.search(r"\b(?:storage|space|jagah|disk)\b.*\bkitna\b|\bkitna (?:storage|space|jagah)\b", plain):
        return "how much disk space do I have"
    if re.search(r"\bram\b.*\bkitna\b|\bkitna ram\b", plain):
        return "how much memory do I have"
    if re.fullmatch(
        r"(?:kaunsa|kaun(?: s[aei])?|kya kya) (?:apps?|programs?|windows?) (?:khol|khul\w*|open|chal\w*)\b.*", plain
    ):
        return "which apps are open"
    if found := _words_after(said):
        return found
    if said.has("awaz"):
        if said.has("nahi"):
            return "I can't hear anything"
        if m := re.search(r"\b(kam|dhire|zyada|tez)(?: hai)?$", plain):
            return f"turn the volume {'up' if m[1] in ('kam', 'dhire') else 'down'}"
    if m := re.fullmatch(
        r"(?P<x>.+?) (?:kaam )?nahi (?:chal|kar|khul|connect ho|ho|aa) (?:raha|rahi|rahe|pa raha|pa rahi)(?: hai)?",
        plain,
    ):
        what = said[: len(m["x"].split())].trim()
        return f"{'this' if len(what) == 1 and what[0] in _THIS else what.latin} is not working"
    if re.fullmatch(r"(?:thoda |aur |page |ko |sa )*(niche|upar)(?: aur)?", plain):
        return "scroll down" if "niche" in plain else "scroll up"
    if said.has("kaise") and (english := _question(said)):
        return english
    if split := _split_verb(said):
        verb, args = split
        if english := _act(verb, args):
            return english
        if verb not in ("bata", "ja", "kar"):
            return None
    if said.has(
        "kya", "kitna", "kaunsa", "kaisa", "hoga", "mausam", "tarikh", "baje", "baja hai", "time", "samay", "battery"
    ):
        if english := _about(said):
            return english
    if said[-1] == "chahiye" if said else False:
        return None
    return _question(said)


def is_hindi(text: str) -> bool:
    """Whether `text` has Hindi in it: words that no English sentence has, in
    either script. English in Devanagari letters ("ओपन नोटपैड") is English."""
    said = _Said.of(text)
    deva = [(w, f) for w, f in said.words if _DEVA.search(w)]
    if deva and len(deva) == len(said.words):
        return True  # nothing in it is English
    # "Kholo", "likhiye": no name looks like that, "Suna" does.
    hindi = sum(
        2
        if _DEVA.search(w) or f in _VERBS | {"kar"} and w.lower() != f and re.search(r"(?:o|iye|na)$", w.lower())
        else 1
        for w, f in said.words
        if f in _HINDI and w.lower() not in _ENGLISH_TOO
    )
    # "Send this to Suna": one such word among English ones is a name.
    english = sum(w.lower() in _ONLY_ENGLISH for w, _ in said.words)
    return hindi > (1 if english else 0)


_ONLY_ENGLISH = frozenset(
    "the this these those of for my your an with from you it and what who how why when where which i was are be".split()
)
# Spellings in the lexicon that are also English words.
_ENGLISH_TOO = frozenset(
    "band bund do le may men me he h or per is use us new date side volume sound brightness song songs music weather news poem story joke"
    " jokes letter help hours hour minutes minute second seconds min sec pc computer laptop bad kal fir suit mint hay kay chal sun sab"
    " may par kia bare bade pure rat bear use yeah tu ap baja khul dal keh kr jaga".split()
)


def _parts(said: _Said) -> list[_Said]:
    """The requests in "YouTube kholo aur lofi beats chalao"."""
    words, out, now = said.words, [], []
    i = 0
    while i < len(words):
        form = words[i][1]
        pair = (words[i][0].lower(), words[i + 1][1]) if i + 1 < len(words) else ("", "")
        opened = form == "khol" or form == "kar" and bool(now) and now[-1][1] == "open"
        if form in _AND or pair in _AFTER_THAT:
            out.append(_Said(now))
            now = []
            i += 1 if form in _AND else 2
            continue
        now.append(words[i])
        i += 1
        if not opened or i >= len(words) or words[i][1] not in _KE:
            continue
        j = i + 1
        if j < len(words) and words[j][1] == "mujhe":
            j += 1
        if all(f in _POLITELY or f in _AFTER_VERB for _, f in words[j:]):
            break  # "khol ke do", "khol kar dikhao"
        out.append(_Said(now))
        now = []
        i += 1
    out.append(_Said(now))
    return [p for p in out if p]


def to_english(text: str) -> str | None:
    """The English request that means the same as `text`, or None when there is
    no Hindi in it, or it is not understood."""
    if not isinstance(text, str) or not text.strip() or len(text) > MAX_CHARS or "\n" in text.strip():
        return None
    s = wording(_in_english(text)).strip(" .!?।")
    if not s:
        return None
    if not is_hindi(text):
        # "सेट the volume to thirty": English all the same.
        return latin(s) if _DEVA.search(text) else None
    said = _Said.of(s)
    while said and said.forms[0] == "freefall":
        said = said[1:]
    if not said:
        return None
    # One after the other, when every part says something by itself.
    parts = _parts(said)
    if 1 < len(parts) <= 4:
        done = [
            _clause(p)
            if is_hindi(p.text)
            else (p.text if phrases.match(p.text, can=frozenset({"open", "system"})) else None)
            for p in parts
        ]
        if all(done):
            return _joined([d for d in done if d])
    return _clause(parts[0] if len(parts) == 1 else said)


def _joined(parts: list[str]) -> str:
    # "open YouTube", then "play X on YouTube": the second says it all.
    if len(parts) == 2 and (m := re.fullmatch(r"open (.+)", parts[0])):
        place = re.sub(r"\s", "", m[1].lower())
        if place in ("youtube", "spotify", "google", "amazon", "flipkart"):
            for how in (
                r"play (.+?)(?: on youtube)?",
                r"search (?:for|youtube for|google for) (.+)",
                r"open a youtube (?:video|tutorial) about (.+)",
            ):
                if found := re.fullmatch(how, parts[1], re.I):
                    if how.startswith("play"):
                        return f"play {found[1]} on {m[1]}"
                    return f"search {m[1]} for {found[1]}"
        # "Notepad kholo aur hello likho"
        if found := re.fullmatch(r"type (.+)", parts[1]):
            return f"type {found[1]} in {m[1]}"
        if re.match(r"write an? ", parts[1]):
            return f"{parts[1]} in {m[1]}"
    return " and then ".join(parts)


_Act = Callable[[_Said], str | None]
