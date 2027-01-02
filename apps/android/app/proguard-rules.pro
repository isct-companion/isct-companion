# rustls-platform-verifier's Kotlin half is reached only through JNI.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
# LiteRT is used only through its native library (Core opens libLiteRt.so);
# its Java classes refer to the excluded litert-api module and are removed.
-dontwarn org.tensorflow.lite.**
# A navigation route finds the class of an enum argument by its name.
-keepnames enum app.isctcompanion.**
