# The JNI bridge is reached reflectively from native code, so keep its symbols.
-keepclasseswithmembernames class ai.runmax.core.Native {
    native <methods>;
}
-keep class ai.runmax.core.Native { *; }
-keep class ai.runmax.RecordService { *; }
-keep class ai.runmax.RecordReceiver { *; }
-keep class ai.runmax.MainActivity { *; }
-dontwarn java.lang.invoke.*
