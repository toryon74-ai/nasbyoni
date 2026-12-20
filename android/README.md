# Application Android nasbyoni

Une application légère (WebView) qui ouvre l'interface de votre NAS en plein écran :

- détection automatique du NAS sur le Wi-Fi (annonce mDNS `_nasbyoni._tcp`) ou saisie de l'adresse ;
- envoi de fichiers et de photos depuis le téléphone, téléchargements vers « Téléchargements » ;
- vidéos en plein écran, apps Docker et consoles de VM ;
- bouton « retour » qui ferme d'abord la fenêtre ouverte dans l'interface ;
- page « NAS injoignable » avec « Réessayer » / « Changer de NAS ».

## Construire

L'APK est construit par GitHub Actions et attaché à chaque release (`nasbyoni.apk`).
Pour une construction à la demande : **Actions › Application Android › Run workflow**.

En local (Android Studio ou SDK + Gradle 8.9, JDK 17) :

```bash
cd android
gradle assembleRelease        # → app/build/outputs/apk/release/app-release.apk
```

## Signature

Sans configuration, l'APK est signé avec la clé de debug : il s'installe, mais Android refusera
une mise à jour si vous changez ensuite de clé. Pour une clé définitive, créez-la une fois :

```bash
keytool -genkeypair -v -keystore nasbyoni.jks -alias nasbyoni -keyalg RSA -keysize 4096 -validity 36500
base64 -w0 nasbyoni.jks   # → secret ANDROID_KEYSTORE_B64
```

puis ajoutez dans les secrets du dépôt : `ANDROID_KEYSTORE_B64`, `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`. Gardez `nasbyoni.jks` en lieu sûr.
